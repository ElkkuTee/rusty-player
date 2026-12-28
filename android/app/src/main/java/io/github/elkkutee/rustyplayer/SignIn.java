package io.github.elkkutee.rustyplayer;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.os.Build;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.util.Log;

/**
 * Keeps the app awake and online while the person signs in in their browser.
 * Android freezes an app behind another one within seconds, and Spotify's answer would never arrive.
 */
public final class SignIn extends Service {
    private static final String CHANNEL = "sign-in";
    private static final int NOTE = 2;
    /** What loads right after signing in also needs the connection. */
    private static final long AFTER = 20 * 1000;

    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static volatile SignIn running;
    private static int waiting;
    private static final Runnable LEAVE = SignIn::quit;

    /** Called from Rust before the browser opens, while the app is still in front. */
    public static void start(Context context) {
        Context app = context.getApplicationContext();
        MAIN.post(() -> {
            waiting++;
            MAIN.removeCallbacks(LEAVE);
        });
        try {
            app.startForegroundService(new Intent(app, SignIn.class));
        } catch (IllegalStateException e) {
            Log.w("rusty-player", "the sign-in could not stay awake", e);
        }
    }

    /** Called from Rust once for each start. */
    public static void done() {
        MAIN.post(() -> {
            waiting--;
            if (waiting == 0) MAIN.postDelayed(LEAVE, AFTER);
        });
    }

    /** Also called from Rust right before the app ends. */
    public static void quit() {
        SignIn now = running;
        if (now != null) now.stopSelf();
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int id) {
        running = this;
        NotificationChannel channel = new NotificationChannel(CHANNEL, getString(R.string.sign_in), NotificationManager.IMPORTANCE_LOW);
        channel.setShowBadge(false);
        getSystemService(NotificationManager.class).createNotificationChannel(channel);
        Intent app = getPackageManager().getLaunchIntentForPackage(getPackageName());
        Notification note = new Notification.Builder(this, CHANNEL)
                .setContentTitle(getString(R.string.signing_in))
                .setSmallIcon(R.drawable.ic_note)
                .setContentIntent(PendingIntent.getActivity(this, 0, app, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT))
                .build();
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            startForeground(NOTE, note, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC);
        } else {
            startForeground(NOTE, note);
        }
        return START_NOT_STICKY;
    }

    @Override
    public void onTimeout(int id, int type) {
        stopSelf();
    }

    @Override
    public void onTaskRemoved(Intent intent) {
        stopSelf();
    }

    @Override
    public void onDestroy() {
        running = null;
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }
}
