package lx.music.mobile;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.util.Log;

/** The device has started. Only who asked for it in the settings gets the player with it. */
public final class Boot extends BroadcastReceiver {
    @Override
    public void onReceive(Context context, Intent intent) {
        if (!context.getSharedPreferences("app", 0).getBoolean("boot", false)) return;
        try {
            context.startForegroundService(new Intent(context, PlayerService.class).setAction(PlayerService.BOOT));
        } catch (RuntimeException e) {
            Log.w(Core.TAG, "boot", e);
        }
    }
}
