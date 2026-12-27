package io.github.elkkutee.rustyplayer;

import android.Manifest;
import android.app.Activity;
import android.content.Context;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.os.Build;
import android.provider.MediaStore;
import android.view.View;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;

/** The settings that change how the app behaves on the phone, and the music that is already on it. */
@SuppressWarnings("deprecation") // the older ways are for Android 10 and below
public final class Phone {
    private static final int FULL = View.SYSTEM_UI_FLAG_FULLSCREEN | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
            | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN | View.SYSTEM_UI_FLAG_LAYOUT_STABLE;

    private Phone() {}

    /** Called from Rust: whether the screen stays on, and whether the bar at the top is hidden. */
    public static void screen(Activity activity, boolean lit, boolean full) {
        activity.runOnUiThread(() -> {
            Window window = activity.getWindow();
            if (lit) window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            else window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            View decor = window.getDecorView();
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                WindowInsetsController bars = decor.getWindowInsetsController();
                if (bars == null) return;
                bars.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
                if (full) bars.hide(WindowInsets.Type.statusBars());
                else bars.show(WindowInsets.Type.statusBars());
            } else {
                int now = decor.getSystemUiVisibility();
                decor.setSystemUiVisibility(full ? now | FULL : now & ~(View.SYSTEM_UI_FLAG_FULLSCREEN | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY));
            }
        });
    }

    private static String permission() {
        return Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU ? Manifest.permission.READ_MEDIA_AUDIO : Manifest.permission.READ_EXTERNAL_STORAGE;
    }

    public static boolean mayRead(Context context) {
        return context.checkSelfPermission(permission()) == PackageManager.PERMISSION_GRANTED;
    }

    /** Android asks the person. The answer shows in mayRead. */
    public static void ask(Activity activity) {
        activity.runOnUiThread(() -> activity.requestPermissions(new String[] {permission()}, 1));
    }

    /** The files Android knows as music, one on each line. Ringtones and voice messages are not among them. */
    public static String songs(Context context) {
        StringBuilder found = new StringBuilder();
        String[] what = {MediaStore.Audio.Media.DATA};
        String music = MediaStore.Audio.Media.IS_MUSIC + " != 0";
        try (Cursor rows = context.getContentResolver().query(MediaStore.Audio.Media.EXTERNAL_CONTENT_URI, what, music, null, MediaStore.Audio.Media.TITLE)) {
            while (rows != null && rows.moveToNext()) {
                String path = rows.getString(0);
                if (path != null && path.indexOf('\n') < 0) found.append(path).append('\n');
            }
        }
        return found.toString();
    }
}
