package app.gamedock.mobile;

import android.app.Notification;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.IBinder;
import android.os.PowerManager;
import org.json.JSONObject;

/** Tells friends what is being played while a game that GameDock started is open. */
public final class PlayService extends Service {
    private static final long EVERY = 60000, LONGEST = 4 * 3600000L;
    private HandlerThread thread;
    private Handler work;
    private String app, name;
    private long started;
    private int away;

    private final Runnable check = new Runnable() {
        @Override public void run() {
            if (System.currentTimeMillis() - started > LONGEST || !stillPlaying()) {
                stopSelf();
                return;
            }
            tell(PlayService.this, name);
            work.postDelayed(this, EVERY);
        }
    };

    @Override public int onStartCommand(Intent intent, int flags, int id) {
        if (intent == null) {
            stopSelf();
            return START_NOT_STICKY;
        }
        app = intent.getStringExtra("app");
        name = intent.getStringExtra("name");
        started = System.currentTimeMillis();
        away = 0;
        startForeground(1, note());
        if (thread == null) {
            thread = new HandlerThread("playing");
            thread.start();
            work = new Handler(thread.getLooper());
        }
        work.removeCallbacks(check);
        work.post(check);
        return START_NOT_STICKY;
    }

    /** Two looks in a row have to agree, so a quick reply to a message doesn't end it. */
    private boolean stillPlaying() {
        boolean here = ((PowerManager) getSystemService(Context.POWER_SERVICE)).isInteractive();
        if (here && Usage.allowed(this)) {
            String front = Usage.front(this, started - 1000);
            here = front == null || front.equals(app) || front.equals(getPackageName()) && System.currentTimeMillis() - started < 15000;
        }
        away = here ? 0 : away + 1;
        return away < 2;
    }

    private static void tell(Context c, String playing) {
        if (Net.secrets(c).getString("key", null) == null) return;
        try {
            Net.friends(c, "sync", new JSONObject().put("playing", playing).toString());
        } catch (org.json.JSONException ignored) {
        }
    }

    private Notification note() {
        Notification.Builder b = new Notification.Builder(this);
        // Channels came with Android 8, which is newer than the library this is compiled with.
        try {
            Class<?> type = Class.forName("android.app.NotificationChannel");
            Object channel = type.getConstructor(String.class, CharSequence.class, int.class).newInstance("playing", "Playing now", 2);
            NotificationManager.class.getMethod("createNotificationChannel", type).invoke(getSystemService(NOTIFICATION_SERVICE), channel);
            Notification.Builder.class.getMethod("setChannelId", String.class).invoke(b, "playing");
        } catch (Exception ignored) {
        }
        PendingIntent back = PendingIntent.getActivity(this, 0, new Intent(this, MainActivity.class), PendingIntent.FLAG_IMMUTABLE);
        return b.setSmallIcon(R.drawable.note).setContentTitle("Playing " + name).setContentText("Your friends can see this. Tap to go back to GameDock.")
            .setOngoing(true).setContentIntent(back).build();
    }

    @Override public void onDestroy() {
        if (thread != null) {
            work.removeCallbacks(check);
            final Context c = getApplicationContext();
            work.post(new Runnable() {
                @Override public void run() { tell(c, ""); }
            });
            thread.quitSafely();
        }
        super.onDestroy();
    }

    @Override public IBinder onBind(Intent intent) { return null; }
}
