package app.gamedock.mobile;

import android.app.Activity;
import android.app.PendingIntent;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.BroadcastReceiver;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageInfo;
import android.content.pm.PackageInstaller;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Matrix;
import android.graphics.drawable.Drawable;
import android.media.ExifInterface;
import android.net.Uri;
import android.os.Bundle;
import android.os.Process;
import android.provider.Settings;
import android.view.InputDevice;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.webkit.JavascriptInterface;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import org.json.JSONArray;
import org.json.JSONObject;

/** The window. The screens are in assets, and this side does what only an app may do. */
public final class MainActivity extends Activity {
    /** Never leaves the phone: every request to it is answered in this file. */
    private static final String HOME = "https://gamedock.local/";
    private static final int PICK = 7;

    private WebView web;
    private final ExecutorService work = Executors.newFixedThreadPool(5);
    private String picking = "", pickCall = "";
    private long stickMoved;

    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        if (saved != null) {
            picking = saved.getString("picking", "");
        }
        registerReceiver(installed, new IntentFilter(INSTALLED));
        web = new WebView(this);
        web.setBackgroundColor(Color.rgb(26, 31, 39));
        web.setOverScrollMode(WebView.OVER_SCROLL_NEVER);
        web.getSettings().setJavaScriptEnabled(true);
        web.getSettings().setAllowFileAccess(false);
        web.getSettings().setAllowContentAccess(false);
        web.setWebViewClient(new Client());
        web.addJavascriptInterface(new Bridge(), "Native");
        setContentView(web);
        web.requestFocus();
        web.loadUrl(HOME);
    }

    @Override protected void onSaveInstanceState(Bundle out) {
        super.onSaveInstanceState(out);
        out.putString("picking", picking);
    }

    @Override protected void onResume() {
        super.onResume();
        stopService(new Intent(this, PlayService.class));
        web.onResume();
        js("window.onReturn && onReturn()");
    }

    @Override protected void onPause() {
        js("window.onAway && onAway()");
        web.onPause();
        super.onPause();
    }

    @Override protected void onDestroy() {
        unregisterReceiver(installed);
        work.shutdown();
        web.destroy();
        super.onDestroy();
    }

    @Override public void onBackPressed() {
        web.evaluateJavascript("window.goBack ? goBack() : false", new android.webkit.ValueCallback<String>() {
            @Override public void onReceiveValue(String handled) {
                if (!"true".equals(handled)) moveTaskToBack(true);
            }
        });
    }

    private void js(final String code) {
        if (web != null) web.evaluateJavascript(code, null);
    }

    private void answer(final String call, final Object value, final String error) {
        final String code = "window.answer && answer(" + JSONObject.quote(call) + "," + (value == null ? "null" : JSONObject.quote(value.toString()))
            + "," + (error == null ? "null" : JSONObject.quote(error)) + ")";
        runOnUiThread(new Runnable() {
            @Override public void run() {
                if (!isDestroyed()) js(code.replace("\u2028", "\\u2028").replace("\u2029", "\\u2029"));
            }
        });
    }

    // ------------------------------------------------------------ controllers

    @Override public boolean dispatchKeyEvent(KeyEvent e) {
        String press = null;
        switch (e.getKeyCode()) {
            case KeyEvent.KEYCODE_DPAD_UP: press = "up"; break;
            case KeyEvent.KEYCODE_DPAD_DOWN: press = "down"; break;
            case KeyEvent.KEYCODE_DPAD_LEFT: press = "left"; break;
            case KeyEvent.KEYCODE_DPAD_RIGHT: press = "right"; break;
            case KeyEvent.KEYCODE_DPAD_CENTER: case KeyEvent.KEYCODE_BUTTON_A: press = "ok"; break;
            case KeyEvent.KEYCODE_BUTTON_B: press = "back"; break;
            case KeyEvent.KEYCODE_BUTTON_X: press = "play"; break;
            case KeyEvent.KEYCODE_BUTTON_L1: press = "before"; break;
            case KeyEvent.KEYCODE_BUTTON_R1: press = "after"; break;
        }
        if (press == null) return super.dispatchKeyEvent(e);
        if (e.getAction() == KeyEvent.ACTION_DOWN && (e.getRepeatCount() == 0 || press.length() > 1 && "updownleftright".contains(press))) press(press);
        return true;
    }

    private void press(String name) {
        if (name.equals("back")) onBackPressed();
        else js("window.pad && pad('" + name + "')");
    }

    @Override public boolean dispatchGenericMotionEvent(MotionEvent e) {
        if ((e.getSource() & InputDevice.SOURCE_JOYSTICK) != InputDevice.SOURCE_JOYSTICK || e.getAction() != MotionEvent.ACTION_MOVE) return super.dispatchGenericMotionEvent(e);
        float x = e.getAxisValue(MotionEvent.AXIS_HAT_X), y = e.getAxisValue(MotionEvent.AXIS_HAT_Y);
        if (x == 0 && y == 0) {
            x = e.getAxisValue(MotionEvent.AXIS_X);
            y = e.getAxisValue(MotionEvent.AXIS_Y);
        }
        if (Math.max(Math.abs(x), Math.abs(y)) < 0.55f) {
            stickMoved = 0;
        } else if (e.getEventTime() - stickMoved > 260) {
            stickMoved = e.getEventTime();
            press(Math.abs(x) > Math.abs(y) ? (x > 0 ? "right" : "left") : (y > 0 ? "down" : "up"));
        }
        return true;
    }

    // ------------------------------------------------------------ pages and pictures

    private final class Client extends WebViewClient {
        @Override public boolean shouldOverrideUrlLoading(WebView view, String url) {
            return !url.equals(HOME);
        }

        @Override public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
            Uri url = request.getUrl();
            if (!"gamedock.local".equals(url.getHost())) return null;
            List<String> path = url.getPathSegments();
            try {
                String first = path.isEmpty() ? "index.html" : path.get(0);
                if (first.equals("icon") && path.size() == 2) return reply("image/png", icon(path.get(1)));
                if (first.equals("picture") && path.size() == 2) {
                    File f = picture(path.get(1));
                    if (f.isFile()) return reply("image/jpeg", new FileInputStream(f));
                } else if (first.equals("index.html")) {
                    return reply("text/html", getAssets().open(first));
                } else if (first.equals("app.js")) {
                    return reply("text/javascript", getAssets().open(first));
                } else if (first.equals("app.css")) {
                    return reply("text/css", getAssets().open(first));
                }
            } catch (Exception ignored) {
            }
            WebResourceResponse none = reply("text/plain", new ByteArrayInputStream(new byte[0]));
            none.setStatusCodeAndReasonPhrase(404, "Not found");
            return none;
        }

        // Only on Android 8 and later. Without it, Android closes the app when its web engine stops.
        public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail detail) {
            recreate();
            return true;
        }
    }

    private static WebResourceResponse reply(String type, InputStream body) {
        return new WebResourceResponse(type, type.startsWith("text") ? "utf-8" : null, body);
    }

    private InputStream icon(String app) throws Exception {
        PackageManager pm = getPackageManager();
        Drawable d = pm.getApplicationIcon(app);
        Bitmap b = Bitmap.createBitmap(192, 192, Bitmap.Config.ARGB_8888);
        synchronized (MainActivity.class) {
            d.setBounds(0, 0, 192, 192);
            d.draw(new Canvas(b));
        }
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        b.compress(Bitmap.CompressFormat.PNG, 100, out);
        b.recycle();
        return new ByteArrayInputStream(out.toByteArray());
    }

    /** "background", or a game's package name. */
    private File picture(String name) {
        File dir = new File(getFilesDir(), "pictures");
        dir.mkdirs();
        return new File(dir, name.replaceAll("[^A-Za-z0-9._]", "") + ".jpg");
    }

    @Override protected void onActivityResult(int request, int result, final Intent data) {
        if (request != PICK) return;
        final String target = picking, call = pickCall;
        picking = pickCall = "";
        if (result != RESULT_OK || data == null || data.getData() == null || target.isEmpty()) {
            answer(call, "false", null);
            return;
        }
        work.execute(new Runnable() {
            @Override public void run() {
                try {
                    savePicture(data.getData(), picture(target), target.equals("background") ? 2200 : 1100);
                    answer(call, "true", null);
                } catch (Throwable e) {
                    answer(call, null, "That picture can't be read. Try a JPG or PNG.");
                }
            }
        });
    }

    private void savePicture(Uri from, File to, int most) throws Exception {
        File copy = File.createTempFile("pick", null, getCacheDir());
        try {
            InputStream in = getContentResolver().openInputStream(from);
            FileOutputStream out = new FileOutputStream(copy);
            try {
                byte[] part = new byte[65536];
                int n;
                while ((n = in.read(part)) > 0) out.write(part, 0, n);
            } finally {
                in.close();
                out.close();
            }
            BitmapFactory.Options o = new BitmapFactory.Options();
            o.inJustDecodeBounds = true;
            BitmapFactory.decodeFile(copy.getPath(), o);
            int big = Math.max(o.outWidth, o.outHeight);
            if (big <= 0) throw new Exception("not a picture");
            o.inJustDecodeBounds = false;
            o.inSampleSize = 1;
            while (big / (o.inSampleSize * 2) >= most) o.inSampleSize *= 2;
            Bitmap b = BitmapFactory.decodeFile(copy.getPath(), o);
            int turn = 0;
            try {
                int way = new ExifInterface(copy.getPath()).getAttributeInt(ExifInterface.TAG_ORIENTATION, 1);
                turn = way == 6 ? 90 : way == 3 ? 180 : way == 8 ? 270 : 0;
            } catch (Exception ignored) {
            }
            float scale = Math.min(1f, most / (float) Math.max(b.getWidth(), b.getHeight()));
            Matrix m = new Matrix();
            m.postScale(scale, scale);
            m.postRotate(turn);
            b = Bitmap.createBitmap(b, 0, 0, b.getWidth(), b.getHeight(), m, true);
            FileOutputStream save = new FileOutputStream(to);
            try {
                b.compress(Bitmap.CompressFormat.JPEG, 88, save);
            } finally {
                save.close();
            }
        } finally {
            copy.delete();
        }
    }

    // ------------------------------------------------------------ updates

    private static final String INSTALLED = "app.gamedock.mobile.INSTALLED";

    /** Android asks the person itself, and refuses anything that isn't signed with GameDock's own key. */
    private final BroadcastReceiver installed = new BroadcastReceiver() {
        @Override public void onReceive(Context c, Intent i) {
            int status = i.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE);
            String said = "The update couldn't be installed. Nothing was changed.";
            if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
                Intent confirm = i.getParcelableExtra(Intent.EXTRA_INTENT);
                try {
                    startActivity(confirm);
                    return;
                } catch (RuntimeException ignored) {
                }
            } else if (status == PackageInstaller.STATUS_SUCCESS) {
                return;
            } else if (status == PackageInstaller.STATUS_FAILURE_ABORTED) {
                said = "The update was cancelled.";
            } else if (status == PackageInstaller.STATUS_FAILURE_STORAGE) {
                said = "There isn't enough space for the update.";
            }
            js("window.updateFailed && updateFailed(" + JSONObject.quote(said) + ")");
        }
    };

    private void update(String url, String sha256) throws Exception {
        File apk = new File(getCacheDir(), "update.apk");
        try {
            Net.download(url, sha256, apk, new Net.Progress() {
                private int last = -1;
                @Override public void at(final int percent) {
                    if (percent == last) return;
                    last = percent;
                    runOnUiThread(new Runnable() {
                        @Override public void run() { if (!isDestroyed()) js("window.updateAt && updateAt(" + percent + ")"); }
                    });
                }
            });
            PackageInstaller installer = getPackageManager().getPackageInstaller();
            PackageInstaller.SessionParams how = new PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL);
            how.setAppPackageName(getPackageName());
            int id = installer.createSession(how);
            PackageInstaller.Session session = installer.openSession(id);
            try {
                OutputStream out = session.openWrite("GameDock", 0, apk.length());
                InputStream in = new FileInputStream(apk);
                try {
                    byte[] part = new byte[65536];
                    int n;
                    while ((n = in.read(part)) > 0) out.write(part, 0, n);
                    session.fsync(out);
                } finally {
                    in.close();
                    out.close();
                }
                // The installer has to add its answer to this, so on Android 12 and later it must be marked as changeable.
                int changeable = android.os.Build.VERSION.SDK_INT >= 31 ? 0x02000000 : 0;
                PendingIntent tell = PendingIntent.getBroadcast(this, id, new Intent(INSTALLED).setPackage(getPackageName()), PendingIntent.FLAG_UPDATE_CURRENT | changeable);
                session.commit(tell.getIntentSender());
            } finally {
                session.close();
            }
        } finally {
            apk.delete();
        }
    }

    // ------------------------------------------------------------ what the screens may ask for

    private JSONArray apps() throws Exception {
        PackageManager pm = getPackageManager();
        Intent main = new Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER);
        JSONArray out = new JSONArray();
        Set<String> seen = new HashSet<String>();
        for (ResolveInfo r : pm.queryIntentActivities(main, 0)) {
            ApplicationInfo a = r.activityInfo.applicationInfo;
            if (a.packageName.equals(getPackageName()) || !seen.add(a.packageName)) continue;
            int category = -1;
            try {
                category = ApplicationInfo.class.getField("category").getInt(a);
            } catch (Exception ignored) {
            }
            String from = null;
            try {
                from = pm.getInstallerPackageName(a.packageName);
            } catch (Exception ignored) {
            }
            PackageInfo p;
            try {
                p = pm.getPackageInfo(a.packageName, 0);
            } catch (PackageManager.NameNotFoundException e) {
                continue;
            }
            out.put(new JSONObject()
                .put("id", a.packageName)
                .put("name", String.valueOf(a.loadLabel(pm)))
                .put("game", category == 0 || (a.flags & ApplicationInfo.FLAG_IS_GAME) != 0)
                .put("from", from == null ? "" : from)
                .put("system", (a.flags & ApplicationInfo.FLAG_SYSTEM) != 0)
                .put("version", p.versionName == null ? "" : p.versionName)
                .put("installed", p.firstInstallTime)
                .put("size", size(a)));
        }
        return out;
    }

    /** With its data when Android lets us see that, otherwise just the program. */
    private long size(ApplicationInfo a) {
        if (Usage.allowed(this)) {
            try {
                Class<?> type = Class.forName("android.app.usage.StorageStatsManager");
                Object s = type.getMethod("queryStatsForPackage", UUID.class, String.class, android.os.UserHandle.class)
                    .invoke(getSystemService("storagestats"), UUID.fromString("41217664-9172-527a-b3d5-edabb50a7d69"), a.packageName, Process.myUserHandle());
                return (Long) s.getClass().getMethod("getAppBytes").invoke(s) + (Long) s.getClass().getMethod("getDataBytes").invoke(s);
            } catch (Exception ignored) {
            }
        }
        long n = new File(a.sourceDir).length();
        if (a.splitSourceDirs != null) for (String f : a.splitSourceDirs) n += new File(f).length();
        return n;
    }

    public final class Bridge {
        /** Saved choices, as the page wrote them. */
        @JavascriptInterface public String load() {
            return getSharedPreferences("state", MODE_PRIVATE).getString("json", "{}");
        }

        @JavascriptInterface public void save(String json) {
            getSharedPreferences("state", MODE_PRIVATE).edit().putString("json", json).apply();
        }

        /** Answers later through answer(call, value, error). */
        @JavascriptInterface public void ask(final String call, final String what, final String input) {
            try {
                work.execute(new Runnable() {
                    @Override public void run() {
                        try {
                            JSONObject in = new JSONObject(input);
                            Object out = handle(call, what, in);
                            if (out != this) answer(call, out, null);
                        } catch (Exception e) {
                            answer(call, null, e.getMessage() == null ? "That didn't work." : e.getMessage());
                        }
                    }

                    private Object handle(final String call, String what, JSONObject in) throws Exception {
                        if (what.equals("apps")) return apps();
                        if (what.equals("usage")) return Usage.allowed(MainActivity.this) ? Usage.read(MainActivity.this) : "null";
                        if (what.equals("get")) return Net.get(in.getString("url"));
                        if (what.equals("me")) {
                            android.content.SharedPreferences s = Net.secrets(MainActivity.this);
                            return new JSONObject().put("on", s.contains("key")).put("linked", s.getBoolean("linked", false));
                        }
                        if (what.equals("friends")) {
                            String path = in.getString("path");
                            if (!path.matches("[a-z]{3,10}")) throw new Exception("That didn't make sense.");
                            return Net.friends(getApplicationContext(), path, in.getJSONObject("body").toString());
                        }
                        if (what.equals("version")) {
                            return new JSONObject().put("version", getPackageManager().getPackageInfo(getPackageName(), 0).versionName)
                                .put("sha256", Net.hashOf(new File(getApplicationInfo().sourceDir)));
                        }
                        if (what.equals("update")) {
                            update(in.getString("url"), in.getString("sha256"));
                            return "true";
                        }
                        if (what.equals("play")) return play(in);
                        if (what.equals("open")) {
                            Uri url = Uri.parse(in.getString("url"));
                            if (!"https".equals(url.getScheme())) throw new Exception("GameDock only opens secure pages.");
                            return go(new Intent(Intent.ACTION_VIEW, url).addCategory(Intent.CATEGORY_BROWSABLE), "There's no browser to open that with.");
                        }
                        if (what.equals("store")) return go(new Intent(Intent.ACTION_VIEW, Uri.parse("market://details?id=" + Uri.encode(in.getString("id")))), "There's no app store to open.");
                        if (what.equals("details")) return go(new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", in.optString("id", getPackageName()), null)), "Couldn't open that.");
                        if (what.equals("allow")) return go(new Intent(Settings.ACTION_USAGE_ACCESS_SETTINGS), "This phone has no usage access screen.");
                        if (what.equals("copy")) {
                            final String text = in.getString("text");
                            runOnUiThread(new Runnable() {
                                @Override public void run() {
                                    ((ClipboardManager) getSystemService(CLIPBOARD_SERVICE)).setPrimaryClip(ClipData.newPlainText("GameDock", text));
                                }
                            });
                            return "true";
                        }
                        if (what.equals("bars")) {
                            final int color = Color.parseColor(in.getString("color"));
                            runOnUiThread(new Runnable() {
                                @Override public void run() {
                                    getWindow().setStatusBarColor(color);
                                    getWindow().setNavigationBarColor(color);
                                    web.setBackgroundColor(color);
                                }
                            });
                            return "true";
                        }
                        if (what.equals("forgetpicture")) {
                            picture(in.getString("for")).delete();
                            return "true";
                        }
                        if (what.equals("pick")) {
                            final String target = in.getString("for");
                            runOnUiThread(new Runnable() {
                                @Override public void run() {
                                    picking = target;
                                    pickCall = call;
                                    try {
                                        startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("image/*"), PICK);
                                    } catch (ActivityNotFoundException e) {
                                        picking = pickCall = "";
                                        answer(call, null, "This phone has no way to pick a picture.");
                                    }
                                }
                            });
                            return this;
                        }
                        throw new Exception("Unknown request.");
                    }
                });
            } catch (java.util.concurrent.RejectedExecutionException ignored) {
            }
        }

        private Object play(JSONObject in) throws Exception {
            String app = in.getString("id");
            Intent start = getPackageManager().getLaunchIntentForPackage(app);
            if (start == null) throw new Exception("That game isn't installed any more.");
            if (in.optBoolean("share") && Net.secrets(MainActivity.this).contains("key")) {
                try {
                    startService(new Intent(MainActivity.this, PlayService.class).putExtra("app", app).putExtra("name", in.getString("name")));
                } catch (IllegalStateException ignored) {
                    // GameDock isn't in front any more. The game matters more than telling friends.
                }
            }
            return go(start, "That game couldn't be started.");
        }

        private Object go(Intent intent, String sorry) throws Exception {
            try {
                startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
                return "true";
            } catch (ActivityNotFoundException e) {
                throw new Exception(sorry);
            } catch (SecurityException e) {
                throw new Exception(sorry);
            }
        }
    }
}
