package app.gamedock.mobile;

import android.app.AppOpsManager;
import android.app.usage.UsageEvents;
import android.app.usage.UsageStats;
import android.app.usage.UsageStatsManager;
import android.content.Context;
import android.os.Process;
import java.util.HashMap;
import java.util.Iterator;
import java.util.Map;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/** Play time, read from the record that Android keeps itself. */
final class Usage {
    static boolean allowed(Context c) {
        AppOpsManager ops = (AppOpsManager) c.getSystemService(Context.APP_OPS_SERVICE);
        return ops.checkOpNoThrow(AppOpsManager.OPSTR_GET_USAGE_STATS, Process.myUid(), c.getPackageName()) == AppOpsManager.MODE_ALLOWED;
    }

    private static UsageStatsManager manager(Context c) {
        return (UsageStatsManager) c.getSystemService(Context.USAGE_STATS_SERVICE);
    }

    /** {totals: {package: [milliseconds, last used]}, sessions: [[package, from, to]]} for the last week. */
    static JSONObject read(Context c) throws JSONException {
        long now = System.currentTimeMillis();
        JSONObject totals = new JSONObject();
        Map<String, long[]> sum = new HashMap<String, long[]>();
        for (UsageStats s : manager(c).queryUsageStats(UsageStatsManager.INTERVAL_YEARLY, 0, now)) {
            long[] t = sum.get(s.getPackageName());
            if (t == null) sum.put(s.getPackageName(), t = new long[2]);
            t[0] += s.getTotalTimeInForeground();
            if (s.getTotalTimeInForeground() > 0) t[1] = Math.max(t[1], s.getLastTimeUsed());
        }
        for (Map.Entry<String, long[]> e : sum.entrySet()) {
            if (e.getValue()[0] > 0) totals.put(e.getKey(), new JSONArray().put(e.getValue()[0]).put(e.getValue()[1]));
        }
        JSONArray sessions = new JSONArray();
        Map<String, Long> open = new HashMap<String, Long>();
        UsageEvents events = manager(c).queryEvents(now - 7L * 86400000L, now);
        UsageEvents.Event e = new UsageEvents.Event();
        while (events != null && events.hasNextEvent()) {
            events.getNextEvent(e);
            int type = e.getEventType();
            if (type == UsageEvents.Event.MOVE_TO_FOREGROUND) {
                if (!open.containsKey(e.getPackageName())) open.put(e.getPackageName(), e.getTimeStamp());
            } else if (type == UsageEvents.Event.MOVE_TO_BACKGROUND) {
                close(sessions, open.remove(e.getPackageName()), e.getPackageName(), e.getTimeStamp());
            } else if (type == 26 || type == 27) { // the phone was switched off or on
                for (Iterator<Map.Entry<String, Long>> i = open.entrySet().iterator(); i.hasNext();) {
                    Map.Entry<String, Long> o = i.next();
                    if (type == 26) close(sessions, o.getValue(), o.getKey(), e.getTimeStamp());
                    i.remove();
                }
            }
        }
        return new JSONObject().put("totals", totals).put("sessions", sessions);
    }

    private static void close(JSONArray out, Long from, String app, long to) {
        if (from != null && to > from) out.put(new JSONArray().put(app).put(from.longValue()).put(to));
    }

    /** The app that came to the front most recently since then, or null when nothing did. */
    static String front(Context c, long since) {
        UsageEvents events = manager(c).queryEvents(since, System.currentTimeMillis());
        UsageEvents.Event e = new UsageEvents.Event();
        String app = null;
        while (events != null && events.hasNextEvent()) {
            events.getNextEvent(e);
            if (e.getEventType() == UsageEvents.Event.MOVE_TO_FOREGROUND) app = e.getPackageName();
        }
        return app;
    }
}
