package io.github.elkkutee.rustyplayer;

import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import android.media.browse.MediaBrowser;
import android.os.Handler;
import android.os.Looper;
import android.provider.Settings;
import android.util.Log;

/** The normal Spotify app plays the music. This wakes it up without putting it on the screen. */
public final class Spotify {
    private static final String PACKAGE = "com.spotify.music";
    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static MediaBrowser bound;

    private Spotify() {}

    /** False when Spotify is not on this phone. */
    public static boolean wake(Context context) {
        Context app = context.getApplicationContext();
        PackageManager packages = app.getPackageManager();
        if (packages.getLaunchIntentForPackage(PACKAGE) == null) return false;
        MAIN.post(() -> {
            for (ResolveInfo found : packages.queryIntentServices(new Intent("android.media.browse.MediaBrowserService").setPackage(PACKAGE), 0)) {
                if (bound != null) bound.disconnect();
                // Being connected is enough: Spotify runs then, and shows up as a device.
                bound = new MediaBrowser(app, new ComponentName(PACKAGE, found.serviceInfo.name), new MediaBrowser.ConnectionCallback() {
                    @Override public void onConnected() { Log.i("rusty-player", "Spotify is awake"); }
                    @Override public void onConnectionFailed() { Log.i("rusty-player", "Spotify woke up but did not let us in"); }
                }, null);
                bound.connect();
                return;
            }
        });
        return true;
    }

    /** What this phone is called, which is how Spotify lists it. */
    public static String name(Context context) {
        String name = Settings.Global.getString(context.getContentResolver(), Settings.Global.DEVICE_NAME);
        return name == null ? "" : name;
    }
}
