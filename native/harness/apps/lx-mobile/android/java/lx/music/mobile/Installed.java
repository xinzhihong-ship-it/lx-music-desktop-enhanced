package lx.music.mobile;

import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageInstaller;
import android.os.Build;
import android.util.Log;
import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import org.json.JSONException;
import org.json.JSONObject;

/** Hands a new version of this app to the system, and hears what became of it. */
public final class Installed extends BroadcastReceiver {
    static File apk(Context app) {
        return new File(app.getFilesDir(), "lx-native/update/LX-Music.apk");
    }

    private static final String NO_WINDOW = "系统没有弹出安装窗口，可能被手机拦下了。可以换一种办法安装";

    /** Counts the times something came before the player. The question of the system does. */
    static volatile int covered;

    /**
     * Whether "install" goes to the system's own installer. MIUI up to Android 13 takes a session and calls it off
     * by itself, every time (#44). So does any other system that turned one down before.
     */
    static boolean bySystem(Context app) {
        return Build.VERSION.SDK_INT <= 33 && "Xiaomi".equalsIgnoreCase(Build.MANUFACTURER) || kept(app).getBoolean(BY_SYSTEM, false);
    }

    static void begin(Context app, File apk) {
        say(app, "");
        PackageInstaller installer = app.getPackageManager().getPackageInstaller();
        int id = -1;
        try {
            PackageInstaller.SessionParams how = new PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL);
            how.setAppPackageName(app.getPackageName());
            id = installer.createSession(how);
            try (PackageInstaller.Session session = installer.openSession(id)) {
                try (InputStream in = new FileInputStream(apk); OutputStream out = session.openWrite("base", 0, apk.length())) {
                    byte[] part = new byte[1 << 16];
                    for (int n; (n = in.read(part)) > 0; ) out.write(part, 0, n);
                    session.fsync(out);
                }
                // The system writes its answer into the intent.
                int flags = PendingIntent.FLAG_UPDATE_CURRENT | (Build.VERSION.SDK_INT >= 31 ? PendingIntent.FLAG_MUTABLE : 0);
                session.commit(PendingIntent.getBroadcast(app, id, new Intent(app, Installed.class), flags).getIntentSender());
            }
        } catch (IOException | RuntimeException e) {
            Log.w(Core.TAG, "install", e);
            if (id >= 0) installer.abandonSession(id);
            failed(app, e.getMessage());
        }
    }

    @Override
    public void onReceive(Context context, Intent intent) {
        int status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE);
        if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
            Intent question = intent.getParcelableExtra(Intent.EXTRA_INTENT);
            if (question == null) {
                failed(context, null);
                return;
            }
            int before = covered;
            try {
                context.startActivity(question.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
            } catch (RuntimeException e) {
                Log.w(Core.TAG, "install", e);
                refused(context, NO_WINDOW);
                return;
            }
            // Some systems keep the question back and tell nobody.
            Core.main.postDelayed(() -> {
                if (covered == before) refused(context, NO_WINDOW);
            }, 4000);
        } else if (status == PackageInstaller.STATUS_FAILURE_ABORTED) {
            // The user said no, or the system did in their name.
            refused(context, "安装被取消，或者被手机系统拦下了。可以重试，或者换一种办法安装");
        } else if (status != PackageInstaller.STATUS_SUCCESS) {
            failed(context, intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE));
        }
    }

    private static void failed(Context app, String why) {
        refused(app, why == null ? Core.words("没有装上新版本")[0] : Core.words("没有装上新版本：{}")[0].replace("{}", why));
    }

    /** The next try takes the other way. */
    private static void refused(Context context, String why) {
        kept(context).edit().putBoolean(BY_SYSTEM, true).apply();
        say(context, why);
    }

    /** The card about the new version shows it, with other ways to install it. */
    static void say(Context context, String why) {
        // The system may have ended the player while it asked. Then it is told at the next start.
        synchronized (WHY) {
            kept(context).edit().putString(WHY, why).commit();
        }
        Context app = context.getApplicationContext();
        Core.later(() -> tell(app));
    }

    private static final String WHY = "refused", BY_SYSTEM = "by-system";

    private static SharedPreferences kept(Context app) {
        return app.getSharedPreferences("install", Context.MODE_PRIVATE);
    }

    /** Tells the player what was kept for it, once it runs. */
    static void tell(Context app) {
        if (Core.url == null) return;
        String why;
        synchronized (WHY) {
            why = kept(app).getString(WHY, null);
            if (why == null) return;
            kept(app).edit().remove(WHY).apply();
        }
        try {
            Core.send(new JSONObject().put("cmd", "update").put("action", new JSONObject().put("op", "refused").put("why", why)).toString());
        } catch (JSONException e) {
            Log.w(Core.TAG, "install", e);
        }
    }
}
