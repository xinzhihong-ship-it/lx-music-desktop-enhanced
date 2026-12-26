package lx.music.mobile;

import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageInstaller;
import android.os.Build;
import android.util.Log;
import android.widget.Toast;
import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;

/** Hands a new version of this app to the system, and hears what became of it. */
public final class Installed extends BroadcastReceiver {
    static void begin(Context app, File apk) {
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
            say(app, e.getMessage());
        }
    }

    @Override
    public void onReceive(Context context, Intent intent) {
        int status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE);
        if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
            Intent question = intent.getParcelableExtra(Intent.EXTRA_INTENT);
            if (question == null) return;
            try {
                context.startActivity(question.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
            } catch (RuntimeException e) {
                say(context, e.getMessage());
            }
        } else if (status != PackageInstaller.STATUS_SUCCESS && status != PackageInstaller.STATUS_FAILURE_ABORTED) {
            say(context, intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE));
        }
    }

    private static void say(Context app, String why) {
        Core.main.post(() -> Toast.makeText(app, Core.words("没有装上新版本")[0] + (why == null ? "" : ": " + why), Toast.LENGTH_LONG).show());
    }
}
