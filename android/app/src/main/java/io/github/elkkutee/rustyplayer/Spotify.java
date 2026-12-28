package io.github.elkkutee.rustyplayer;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.ServiceConnection;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import android.net.Uri;
import android.os.Build;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.provider.Settings;
import android.util.Log;

import java.util.ArrayList;
import java.util.List;

/** The normal Spotify app plays the music. This wakes it up without putting it on the screen. */
public final class Spotify {
    private static final String TAG = "rusty-player";
    private static final String PACKAGE = "com.spotify.music";
    /** The parts of Spotify that other apps may start: the one for apps that control it, and the one for cars. */
    private static final String[] DOORS = {
        "com.spotify.mobile.appprotocol.action.START_APP_PROTOCOL_SERVICE",
        "android.media.browse.MediaBrowserService",
    };
    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static final List<Hold> HOLDS = new ArrayList<>();

    private Spotify() {}

    /** As long as this app holds on to Spotify, Android does not freeze it. It may not say a word to us, and that is fine. */
    private static final class Hold implements ServiceConnection {
        boolean alive;

        @Override public void onServiceConnected(ComponentName name, IBinder binder) {
            alive = true;
            Log.i(TAG, "holding " + name.getShortClassName());
        }

        /** Spotify has nothing to say through this door, but it runs. */
        @Override public void onNullBinding(ComponentName name) {
            onServiceConnected(name, null);
        }

        @Override public void onServiceDisconnected(ComponentName name) {
            alive = false;
        }

        @Override public void onBindingDied(ComponentName name) {
            alive = false;
        }
    }

    /** False when Spotify is not on this phone. */
    public static boolean wake(Context context) {
        Context app = context.getApplicationContext();
        if (app.getPackageManager().getLaunchIntentForPackage(PACKAGE) == null) return false;
        MAIN.post(() -> hold(app));
        return true;
    }

    private static void hold(Context app) {
        for (Hold hold : HOLDS) if (hold.alive) return;
        for (Hold hold : HOLDS) app.unbindService(hold);
        HOLDS.clear();
        PackageManager packages = app.getPackageManager();
        for (String door : DOORS) {
            for (ResolveInfo found : packages.queryIntentServices(new Intent(door).setPackage(PACKAGE), 0)) {
                Intent intent = new Intent(door).setComponent(new ComponentName(PACKAGE, found.serviceInfo.name));
                Hold hold = new Hold();
                HOLDS.add(hold);
                try {
                    // Spotify needs a second to start, and asking again meanwhile would only start it over.
                    hold.alive = app.bindService(intent, hold, Context.BIND_AUTO_CREATE | Context.BIND_IMPORTANT);
                    if (!hold.alive) Log.i(TAG, "Spotify keeps " + door + " closed");
                } catch (SecurityException e) {
                    Log.i(TAG, "Spotify keeps " + door + " to itself");
                }
            }
        }
    }

    /** Puts Spotify on the screen, or its page in the store when it is not on this phone. */
    public static void open(Activity activity) {
        Intent intent = activity.getPackageManager().getLaunchIntentForPackage(PACKAGE);
        if (intent == null) intent = new Intent(Intent.ACTION_VIEW, Uri.parse("https://play.google.com/store/apps/details?id=" + PACKAGE));
        try {
            activity.startActivity(intent);
        } catch (ActivityNotFoundException e) {
            Log.w(TAG, "nothing opens Spotify's page");
        }
    }

    /** What Spotify may call this phone, one on each line: the name its owner gave it, or its model. */
    public static String names(Context context) {
        String name = Settings.Global.getString(context.getContentResolver(), Settings.Global.DEVICE_NAME);
        return (name == null ? "" : name) + "\n" + Build.MODEL + "\n" + Build.MANUFACTURER + " " + Build.MODEL;
    }
}
