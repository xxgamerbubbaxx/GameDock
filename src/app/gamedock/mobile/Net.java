package app.gamedock.mobile;

import android.content.Context;
import android.content.SharedPreferences;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import org.json.JSONException;
import org.json.JSONObject;

/** Everything GameDock asks the internet, limited to the addresses it needs. */
final class Net {
    static final String SERVER = "https://gamedock-friends.gamedock-app.workers.dev/";
    private static final String[] HOSTS = {
        "api.github.com", "store-site-backend-static.ak.epicgames.com", "store.steampowered.com", "api.steampowered.com",
        "insider-gaming.com", "videogameschronicle.com", "eurogamer.net", "pcgamer.com", "gamespot.com", "dexerto.com", "gematsu.com",
    };
    private static final int MOST = 6 * 1024 * 1024;

    static boolean allowed(URL url) {
        if (!"https".equals(url.getProtocol()) || url.getUserInfo() != null) return false;
        String host = url.getHost().toLowerCase(java.util.Locale.ROOT);
        for (String h : HOSTS) if (host.equals(h) || host.endsWith("." + h)) return true;
        return false;
    }

    private static HttpURLConnection open(URL url) throws IOException {
        HttpURLConnection c = (HttpURLConnection) url.openConnection();
        c.setConnectTimeout(15000);
        c.setReadTimeout(20000);
        c.setInstanceFollowRedirects(false);
        c.setRequestProperty("User-Agent", "GameDock-Android");
        return c;
    }

    private static String read(InputStream in) throws IOException {
        if (in == null) return "";
        try {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] part = new byte[16384];
            int n;
            while ((n = in.read(part)) > 0) {
                out.write(part, 0, n);
                if (out.size() > MOST) throw new IOException("too big");
            }
            return out.toString("UTF-8");
        } finally {
            in.close();
        }
    }

    static String get(String address) throws IOException {
        URL url = new URL(address);
        for (int hop = 0; hop < 5; hop++) {
            if (!allowed(url)) throw new IOException("not an address GameDock uses");
            HttpURLConnection c = open(url);
            try {
                int code = c.getResponseCode();
                if (code >= 300 && code < 400 && c.getHeaderField("Location") != null) {
                    url = new URL(url, c.getHeaderField("Location"));
                    continue;
                }
                if (code != 200) throw new IOException("answer " + code);
                return read(c.getInputStream());
            } finally {
                c.disconnect();
            }
        }
        throw new IOException("too many redirects");
    }

    interface Progress { void at(int percent); }

    static final String DOWNLOADS = "https://github.com/xxgamerbubbaxx/GameDock/releases/download/";

    /** Saves a new version, but only when it has exactly the fingerprint GitHub gave for it. */
    static void download(String address, String sha256, java.io.File to, Progress progress) throws Exception {
        if (!address.startsWith(DOWNLOADS) || !sha256.matches("[0-9a-f]{64}")) throw new IOException("That isn't a GameDock update.");
        URL url = new URL(address);
        for (int hop = 0; hop < 5; hop++) {
            String host = url.getHost();
            if (!"https".equals(url.getProtocol()) || !(host.equals("github.com") || host.endsWith(".githubusercontent.com"))) break;
            HttpURLConnection c = open(url);
            try {
                int code = c.getResponseCode();
                if (code >= 300 && code < 400 && c.getHeaderField("Location") != null) {
                    url = new URL(url, c.getHeaderField("Location"));
                    continue;
                }
                if (code != 200) break;
                java.security.MessageDigest hash = java.security.MessageDigest.getInstance("SHA-256");
                long all = c.getContentLength(), done = 0;
                InputStream in = c.getInputStream();
                java.io.FileOutputStream out = new java.io.FileOutputStream(to);
                try {
                    byte[] part = new byte[32768];
                    int n;
                    while ((n = in.read(part)) > 0) {
                        out.write(part, 0, n);
                        hash.update(part, 0, n);
                        done += n;
                        if (done > 100L * 1024 * 1024) throw new IOException("The update is too big.");
                        if (all > 0) progress.at((int) (done * 100 / all));
                    }
                } finally {
                    out.close();
                    in.close();
                }
                if (!hex(hash.digest()).equals(sha256)) throw new IOException("The update was damaged on the way. Nothing was changed. Try again.");
                return;
            } finally {
                c.disconnect();
            }
        }
        throw new IOException("The update couldn't be downloaded. Nothing was changed. Try again.");
    }

    static String hex(byte[] bytes) {
        StringBuilder s = new StringBuilder();
        for (byte b : bytes) s.append(String.format("%02x", b));
        return s.toString();
    }

    static String hashOf(java.io.File f) throws Exception {
        java.security.MessageDigest hash = java.security.MessageDigest.getInstance("SHA-256");
        InputStream in = new java.io.FileInputStream(f);
        try {
            byte[] part = new byte[32768];
            int n;
            while ((n = in.read(part)) > 0) hash.update(part, 0, n);
        } finally {
            in.close();
        }
        return hex(hash.digest());
    }

    static SharedPreferences secrets(Context app) {
        return app.getSharedPreferences("friends", Context.MODE_PRIVATE);
    }

    /**
     * One call to the friends server. The key stays on this side and never reaches the page.
     * Calls run one at a time, so a new key can't be mixed up with an old one.
     */
    static synchronized JSONObject friends(Context app, String path, String body) throws JSONException {
        JSONObject out = new JSONObject();
        SharedPreferences store = secrets(app);
        String key = store.getString("key", null);
        HttpURLConnection c = null;
        try {
            c = open(new URL(SERVER + path));
            c.setRequestMethod("POST");
            c.setDoOutput(true);
            c.setRequestProperty("Content-Type", "application/json");
            if (key != null) c.setRequestProperty("Authorization", "Bearer " + key);
            OutputStream send = c.getOutputStream();
            send.write(body.getBytes("UTF-8"));
            send.close();
            int code = c.getResponseCode();
            String text = read(code < 400 ? c.getInputStream() : c.getErrorStream());
            JSONObject answer;
            try {
                answer = new JSONObject(text);
            } catch (JSONException e) {
                return out.put("status", 500).put("error", "The friends server isn't working right now. Try again later.");
            }
            if (code == 200) {
                String fresh = answer.optString("key", "");
                answer.remove("key");
                if (path.equals("join") || path.equals("use")) {
                    if (fresh.length() != 64) return out.put("status", 500).put("error", "The friends server sent an answer I couldn't read.");
                    SharedPreferences.Editor edit = store.edit().putString("key", fresh);
                    if (path.equals("use")) edit.putBoolean("linked", true);
                    edit.commit();
                }
                boolean linked = store.getBoolean("linked", false);
                // Turning friends off keeps a linked phone in its account. Signing out drops the key.
                if (path.equals("signout") || (path.equals("leave") && !linked)) store.edit().clear().commit();
            } else if (code == 401) {
                store.edit().clear().commit();
            }
            return out.put("status", code).put("error", answer.optString("error", "")).put("body", answer);
        } catch (IOException e) {
            return out.put("status", 0).put("error", "Can't reach the friends server. Check your internet connection.");
        } finally {
            if (c != null) c.disconnect();
        }
    }
}
