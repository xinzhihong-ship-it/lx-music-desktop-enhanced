package lx.music.mobile;

import android.content.Context;
import android.os.Build;
import android.os.Environment;
import android.os.Handler;
import android.os.Looper;
import android.os.storage.StorageManager;
import android.os.storage.StorageVolume;
import android.util.Log;
import java.io.File;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import org.json.JSONException;
import org.json.JSONObject;

/** The player itself, which is the Rust library. It lives as long as the process. */
final class Core {
    static final String TAG = "LXMusic";

    static {
        System.loadLibrary("lxmobile");
    }

    /** Hears on the main thread what the player says about itself. */
    interface Listener {
        void changed(JSONObject state);
    }

    // Answers that begin with `!` are errors.
    private static native String start(Context app, String data, String cache, String home, String music);
    private static native String act(String command);
    private static native String sound(boolean on);
    private static native String state(int limit, boolean fresh);
    private static native String play(String id);
    private static native void folders(String[] namesAndPaths);
    private static native String[] say(String locale, String[] texts);
    static native byte[] cover();
    static native String browse(String id);

    static final Handler main = new Handler(Looper.getMainLooper());
    private static final ExecutorService work = Executors.newSingleThreadExecutor();
    private static final List<Listener> listeners = new CopyOnWriteArrayList<>();
    private static boolean opened;
    /** The address of the page, or why there is none. */
    static volatile String url, trouble;
    static volatile JSONObject last;
    /** Counts on where the last state left off. */
    static volatile long lastAt;

    static void listen(Listener l) {
        listeners.add(l);
        JSONObject now = last;
        if (now != null) l.changed(now);
    }

    static void leave(Listener l) {
        listeners.remove(l);
    }

    /** Starts the player unless it runs. `then` comes on the main thread once it does. */
    static synchronized void open(Context context, Runnable then) {
        Context app = context.getApplicationContext();
        work.execute(() -> {
            if (url == null) {
                File home = Environment.getExternalStorageDirectory();
                File music = new File(home, Environment.DIRECTORY_DOWNLOADS);
                String got = start(app, app.getFilesDir().getPath(), app.getCacheDir().getPath(), home.getPath(), music.getPath());
                if (got.startsWith("!")) trouble = got.substring(1);
                else url = got;
                offerFolders(app);
                Installed.tell(app);
            }
            if (then != null) main.post(then);
        });
        if (opened) return;
        opened = true;
        Thread watch = new Thread(Core::watch, "lx-state");
        watch.setDaemon(true);
        watch.start();
    }

    private static void watch() {
        boolean fresh = true;
        while (true) {
            if (url == null) {
                if (trouble != null) return;
                android.os.SystemClock.sleep(50);
                continue;
            }
            String text = state(60000, fresh);
            fresh = false;
            if (text == null) continue;
            try {
                JSONObject state = new JSONObject(text);
                lastAt = android.os.SystemClock.elapsedRealtime();
                last = state;
                main.post(() -> {
                    for (Listener l : listeners) l.changed(state);
                    // Whoever listens later has not been asked.
                    state.remove("asked");
                });
            } catch (JSONException e) {
                Log.e(TAG, "state", e);
            }
        }
    }

    /** Commands wait for each other, never the screen for them. */
    static void send(String command) {
        work.execute(() -> note(act(command)));
    }

    static void option(String key, Object value) {
        try {
            JSONObject set = new JSONObject().put("op", "set").put("settings", new JSONObject().put(key, value));
            send(new JSONObject().put("cmd", "options").put("action", set).toString());
        } catch (JSONException e) {
            Log.e(TAG, "option", e);
        }
    }

    static void link(String link) {
        try {
            send(new JSONObject().put("cmd", "open-link").put("link", link).toString());
        } catch (JSONException e) {
            Log.e(TAG, "link", e);
        }
    }

    static void playing(boolean on) {
        work.execute(() -> note(sound(on)));
    }

    static void choose(String id) {
        work.execute(() -> note(play(id)));
    }

    static void later(Runnable what) {
        work.execute(what);
    }

    private static void note(String answer) {
        if (answer != null && answer.startsWith("!")) Log.w(TAG, answer.substring(1));
    }

    static String[] words(String... texts) {
        return url == null ? texts : say(Locale.getDefault().toLanguageTag(), texts);
    }

    /** Where the song is now. */
    static long position() {
        JSONObject s = last;
        if (s == null) return 0;
        long at = s.optLong("at");
        if (s.optBoolean("playing") && !s.optBoolean("loading")) at += (android.os.SystemClock.elapsedRealtime() - lastAt) * s.optInt("speed", 100) / 100;
        return at;
    }

    /** The storage of the phone, memory cards and sticks, by the names the system gives them. */
    static void offerFolders(Context app) {
        List<String> all = new ArrayList<>();
        File home = Environment.getExternalStorageDirectory();
        String[] names = words("手机存储", "音乐", "下载");
        add(all, names[0], home);
        add(all, names[1], new File(home, Environment.DIRECTORY_MUSIC));
        add(all, names[2], new File(home, Environment.DIRECTORY_DOWNLOADS));
        StorageManager storage = app.getSystemService(StorageManager.class);
        for (StorageVolume v : storage.getStorageVolumes()) {
            File at = place(v);
            if (at != null && !at.equals(home)) add(all, v.getDescription(app), at);
        }
        folders(all.toArray(new String[0]));
    }

    private static void add(List<String> all, String name, File folder) {
        all.add(name);
        all.add(folder.getPath());
    }

    private static File place(StorageVolume v) {
        if (Build.VERSION.SDK_INT >= 30) return v.getDirectory();
        try {
            return new File((String) StorageVolume.class.getMethod("getPath").invoke(v));
        } catch (ReflectiveOperationException | RuntimeException e) {
            return null;
        }
    }
}
