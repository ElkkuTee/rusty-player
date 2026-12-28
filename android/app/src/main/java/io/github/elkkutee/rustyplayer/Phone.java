package io.github.elkkutee.rustyplayer;

import android.Manifest;
import android.app.Activity;
import android.content.Context;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.graphics.Insets;
import android.os.Build;
import android.provider.MediaStore;
import android.view.HapticFeedbackConstants;
import android.view.View;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsAnimation;
import android.view.WindowInsetsController;
import android.view.WindowManager;

import java.util.List;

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

    /** Whether the keyboard is on its way in or out, and tells each step itself. */
    private static boolean moving;

    private static native void nativeCovered(int left, int top, int right, int bottom, int keyboard);

    /** Called from Rust, which hears from then on how much of the window the system and the keyboard cover. */
    public static void watch(Activity activity) {
        activity.runOnUiThread(() -> {
            View decor = activity.getWindow().getDecorView();
            moving = false;
            decor.setOnApplyWindowInsetsListener((view, insets) -> {
                if (!moving) tell(insets);
                return view.onApplyWindowInsets(insets);
            });
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) decor.setWindowInsetsAnimationCallback(new Keyboard(decor));
            tell(decor.getRootWindowInsets());
        });
    }

    private static void tell(WindowInsets insets) {
        if (insets == null) return;
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Insets bars = insets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
            nativeCovered(bars.left, bars.top, bars.right, bars.bottom, insets.getInsets(WindowInsets.Type.ime()).bottom);
            return;
        }
        // Here the keyboard only shows as a bottom that is higher than it can be without one.
        int bottom = insets.getSystemWindowInsetBottom(), bar = Math.min(bottom, insets.getStableInsetBottom());
        nativeCovered(insets.getSystemWindowInsetLeft(), insets.getSystemWindowInsetTop(), insets.getSystemWindowInsetRight(), bar, bottom > bar ? bottom : 0);
    }

    @android.annotation.TargetApi(Build.VERSION_CODES.R)
    private static final class Keyboard extends WindowInsetsAnimation.Callback {
        private final View decor;

        Keyboard(View decor) {
            super(DISPATCH_MODE_CONTINUE_ON_SUBTREE);
            this.decor = decor;
        }

        private static boolean isKeyboard(WindowInsetsAnimation animation) {
            return (animation.getTypeMask() & WindowInsets.Type.ime()) != 0;
        }

        @Override
        public void onPrepare(WindowInsetsAnimation animation) {
            if (isKeyboard(animation)) moving = true;
        }

        @Override
        public WindowInsets onProgress(WindowInsets insets, List<WindowInsetsAnimation> running) {
            if (moving) tell(insets);
            return insets;
        }

        @Override
        public void onEnd(WindowInsetsAnimation animation) {
            if (!isKeyboard(animation)) return;
            moving = false;
            tell(decor.getRootWindowInsets());
        }
    }

    /** Called from Rust: the short tick of a long press. Phones that have it turned off stay quiet. */
    public static void buzz(Activity activity) {
        activity.runOnUiThread(() -> activity.getWindow().getDecorView().performHapticFeedback(HapticFeedbackConstants.LONG_PRESS));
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
