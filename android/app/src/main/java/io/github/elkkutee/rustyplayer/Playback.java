package io.github.elkkutee.rustyplayer;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.ServiceInfo;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.drawable.Icon;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.media.MediaMetadata;
import android.media.session.MediaSession;
import android.media.session.PlaybackState;
import android.os.Build;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.util.Log;

/**
 * Keeps the person's own music playing while the app is not on the screen, and puts
 * its controls on the lock screen, in the notifications and on headphone buttons.
 */
public final class Playback extends Service {
    private static final String TAG = "rusty-player";
    private static final String CHANNEL = "playback";
    private static final int NOTE = 1;
    private static final long PAUSED_FOR = 10 * 60 * 1000;

    // The same numbers are in android.rs.
    private static final int PLAY = 0, PAUSE = 1, NEXT = 2, PREVIOUS = 3, SEEK = 4;

    private static final class Song {
        final String title, artist, cover;
        final long length, position, since;
        final boolean playing;
        /** The hidden web player asks Android for the sound by itself. Asking here too would only silence it. */
        final boolean web;

        Song(String title, String artist, String cover, long length, long position, boolean playing, boolean web) {
            this.title = title;
            this.artist = artist;
            this.cover = cover;
            this.length = length;
            this.position = position;
            this.since = android.os.SystemClock.elapsedRealtime();
            this.playing = playing;
            this.web = web;
        }
    }

    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static Song song;
    private static volatile Playback running;
    private static boolean mix;
    private static final Runnable LEAVE = () -> {
        if (running != null) running.stopSelf();
    };

    private MediaSession session;
    private AudioManager audio;
    private AudioFocusRequest focus;
    private boolean focused, resume;
    private AudioManager.OnModeChangedListener calls;
    private String coverPath;
    private Bitmap cover;

    private static native void nativeAction(int what, long value);

    /** Called from Rust each time the song, the place in it or play and pause changes. */
    public static void show(Context context, String title, String artist, String cover, long length, long position, boolean playing, boolean web) {
        Context app = context.getApplicationContext();
        Song now = new Song(title, artist, cover, length, position, playing, web);
        MAIN.post(() -> {
            song = now;
            if (running != null) {
                running.update();
            } else if (playing) {
                try {
                    app.startForegroundService(new Intent(app, Playback.class));
                } catch (IllegalStateException e) {
                    Log.w(TAG, "playback could not start in the background", e);
                }
            }
        });
    }

    /** Called from Rust: with this on, the music goes on when another app makes sound. */
    public static void mix(boolean on) {
        MAIN.post(() -> {
            mix = on;
            if (running == null) return;
            if (on && running.focused) {
                running.audio.abandonAudioFocusRequest(running.focus);
                running.focused = running.resume = false;
            }
            running.update();
        });
    }

    /** Called from Rust when there is nothing left to play. */
    public static void hide() {
        MAIN.post(() -> {
            song = null;
            if (running != null) running.stopSelf();
        });
    }

    /** Called from Rust right before the app ends. Android would start a service that is still running again, without the app. */
    public static void quit() {
        Playback now = running;
        if (now != null) now.stopSelf();
    }

    private final AudioManager.OnAudioFocusChangeListener onFocus = change -> {
        if (change == AudioManager.AUDIOFOCUS_GAIN) {
            focused = true;
            if (resume) nativeAction(PLAY, 0);
            resume = false;
        } else if (change != AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK) {
            focused = false;
            resume = change == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT && song != null && song.playing;
            nativeAction(PAUSE, 0);
        }
    };

    private final BroadcastReceiver unplugged = new BroadcastReceiver() {
        @Override
        public void onReceive(Context context, Intent intent) {
            nativeAction(PAUSE, 0);
        }
    };

    @Override
    public void onCreate() {
        running = this;
        if (song == null) MAIN.postDelayed(LEAVE, 1000);
        audio = getSystemService(AudioManager.class);
        AudioAttributes music = new AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_MEDIA)
                .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                .build();
        focus = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                .setAudioAttributes(music)
                .setOnAudioFocusChangeListener(onFocus, MAIN)
                .build();
        NotificationChannel channel = new NotificationChannel(CHANNEL, getString(R.string.playback), NotificationManager.IMPORTANCE_LOW);
        channel.setShowBadge(false);
        getSystemService(NotificationManager.class).createNotificationChannel(channel);
        session = new MediaSession(this, "Rusty Player");
        session.setCallback(new MediaSession.Callback() {
            @Override public void onPlay() { nativeAction(PLAY, 0); }
            @Override public void onPause() { nativeAction(PAUSE, 0); }
            @Override public void onStop() { nativeAction(PAUSE, 0); }
            @Override public void onSkipToNext() { nativeAction(NEXT, 0); }
            @Override public void onSkipToPrevious() { nativeAction(PREVIOUS, 0); }
            @Override public void onSeekTo(long at) { nativeAction(SEEK, at); }
        }, MAIN);
        session.setActive(true);
        registerReceiver(unplugged, new IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY));
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            // Without the sound focus nothing else says that the phone rings.
            calls = mode -> {
                if (!mix) return;
                boolean quiet = mode == AudioManager.MODE_NORMAL;
                if (quiet && resume) nativeAction(PLAY, 0);
                if (!quiet && song != null && song.playing) nativeAction(PAUSE, 0);
                resume = !quiet && (resume || song != null && song.playing);
            };
            audio.addOnModeChangedListener(getMainExecutor(), calls);
        }
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int id) {
        String action = intent == null ? null : intent.getAction();
        if (action != null) nativeAction(Integer.parseInt(action), 0);
        // Android wants the notification up right after the start, even when the song is gone already.
        update();
        if (song == null) stopSelf();
        return START_NOT_STICKY;
    }

    private void update() {
        Song now = song != null ? song : new Song("", "", null, 0, 0, false, false);
        MAIN.removeCallbacks(LEAVE);
        if (!now.playing) MAIN.postDelayed(LEAVE, PAUSED_FOR);
        if (now.web && focused) {
            audio.abandonAudioFocusRequest(focus);
            focused = resume = false;
        }
        if (now.playing && !now.web && !focused && !mix) {
            resume = false;
            focused = audio.requestAudioFocus(focus) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED;
            if (!focused) nativeAction(PAUSE, 0);
        }
        if (cover == null || now.cover == null || !now.cover.equals(coverPath)) {
            coverPath = now.cover;
            cover = now.cover == null ? null : BitmapFactory.decodeFile(coverPath);
        }
        session.setMetadata(new MediaMetadata.Builder()
                .putString(MediaMetadata.METADATA_KEY_TITLE, now.title)
                .putString(MediaMetadata.METADATA_KEY_ARTIST, now.artist)
                .putLong(MediaMetadata.METADATA_KEY_DURATION, now.length)
                .putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, cover)
                .build());
        session.setPlaybackState(new PlaybackState.Builder()
                .setActions(PlaybackState.ACTION_PLAY | PlaybackState.ACTION_PAUSE | PlaybackState.ACTION_PLAY_PAUSE
                        | PlaybackState.ACTION_SKIP_TO_NEXT | PlaybackState.ACTION_SKIP_TO_PREVIOUS | PlaybackState.ACTION_SEEK_TO)
                .setState(now.playing ? PlaybackState.STATE_PLAYING : PlaybackState.STATE_PAUSED, now.position, now.playing ? 1f : 0f, now.since)
                .build());
        Notification note = new Notification.Builder(this, CHANNEL)
                .setContentTitle(now.title)
                .setContentText(now.artist)
                .setLargeIcon(cover)
                .setSmallIcon(R.drawable.ic_note)
                .setContentIntent(open())
                .setVisibility(Notification.VISIBILITY_PUBLIC)
                .setOngoing(now.playing)
                .addAction(button(PREVIOUS, R.drawable.ic_previous, R.string.previous))
                .addAction(now.playing ? button(PAUSE, R.drawable.ic_pause, R.string.pause) : button(PLAY, R.drawable.ic_play, R.string.play))
                .addAction(button(NEXT, R.drawable.ic_next, R.string.next))
                .setStyle(new Notification.MediaStyle().setMediaSession(session.getSessionToken()).setShowActionsInCompactView(0, 1, 2))
                .build();
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            startForeground(NOTE, note, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK);
        } else {
            startForeground(NOTE, note);
        }
    }

    private PendingIntent open() {
        Intent app = getPackageManager().getLaunchIntentForPackage(getPackageName());
        return PendingIntent.getActivity(this, 0, app, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    private Notification.Action button(int what, int picture, int name) {
        Intent press = new Intent(this, Playback.class).setAction(String.valueOf(what));
        PendingIntent pending = PendingIntent.getService(this, what, press, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        return new Notification.Action.Builder(Icon.createWithResource(this, picture), getString(name), pending).build();
    }

    /** Swiping the app away ends it, and the music with it. */
    @Override
    public void onTaskRemoved(Intent intent) {
        stopSelf();
    }

    @Override
    public void onDestroy() {
        running = null;
        MAIN.removeCallbacks(LEAVE);
        unregisterReceiver(unplugged);
        audio.abandonAudioFocusRequest(focus);
        if (calls != null && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) audio.removeOnModeChangedListener(calls);
        session.release();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }
}
