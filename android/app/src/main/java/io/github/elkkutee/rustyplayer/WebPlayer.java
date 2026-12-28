package io.github.elkkutee.rustyplayer;

import android.annotation.SuppressLint;
import android.content.Context;
import android.net.Uri;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.webkit.ConsoleMessage;
import android.webkit.JavascriptInterface;
import android.webkit.PermissionRequest;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;

import org.json.JSONObject;

import java.io.DataInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;

/** Spotify's own web player on a page that nobody sees. It makes this app a device of its own, so the Spotify app isn't needed. */
public final class WebPlayer {
    private static final String TAG = "rusty-player";
    /** Android keeps this address free for pages that come from inside an app. */
    private static final String HOME = "https://appassets.androidplatform.net/";
    /** Spotify's player sits in a frame from here. */
    private static final String SPOTIFY = "https://sdk.scdn.co/";
    private static final Handler MAIN = new Handler(Looper.getMainLooper());

    private static WebView page;

    private WebPlayer() {}

    /** Tells web_player.rs what the page says. */
    private static native void nativeHeard(String what, String more);

    /** Called from Rust. When the page is there already, it only connects again if it has to. */
    public static void start(Context context, String name) {
        Context app = context.getApplicationContext();
        MAIN.post(() -> {
            if (page == null) open(app, name);
            else page.evaluateJavascript("join()", null);
        });
    }

    /** Gives Spotify the token it asked for. */
    public static void token(String token) {
        run("give(" + JSONObject.quote(token) + ")");
    }

    public static void run(String script) {
        MAIN.post(() -> {
            if (page != null) page.evaluateJavascript(script, null);
        });
    }

    public static void stop() {
        MAIN.post(() -> {
            if (page == null) return;
            page.destroy();
            page = null;
        });
    }

    @SuppressLint("SetJavaScriptEnabled")
    private static void open(Context app, String name) {
        try {
            page = new WebView(app);
        } catch (RuntimeException e) {
            // Android's browser part is missing, turned off or being updated.
            nativeHeard("initialization_error", String.valueOf(e.getMessage()));
            return;
        }
        WebSettings settings = page.getSettings();
        settings.setJavaScriptEnabled(true);
        settings.setDomStorageEnabled(true);
        settings.setMediaPlaybackRequiresUserGesture(false);
        settings.setAllowFileAccess(false);
        settings.setAllowContentAccess(false);
        // The page is never on the screen, but the music on it matters.
        page.setRendererPriorityPolicy(WebView.RENDERER_PRIORITY_IMPORTANT, false);
        page.addJavascriptInterface(new Object() {
            @JavascriptInterface
            public void say(String what, String more) {
                nativeHeard(what, more);
            }
        }, "app");
        page.setWebChromeClient(new WebChromeClient() {
            /** Spotify's songs are protected, and the page may only play them when the app says yes. */
            @Override public void onPermissionRequest(PermissionRequest request) {
                boolean spotify = SPOTIFY.equals(String.valueOf(request.getOrigin()));
                for (String wanted : request.getResources()) {
                    if (spotify && wanted.equals(PermissionRequest.RESOURCE_PROTECTED_MEDIA_ID)) {
                        request.grant(new String[] {wanted});
                        return;
                    }
                }
                Log.i(TAG, "web player: refused " + request.getOrigin());
                request.deny();
            }

            @Override public boolean onConsoleMessage(ConsoleMessage said) {
                Log.i(TAG, "web player: " + said.messageLevel() + " " + said.message());
                return true;
            }
        });
        page.setWebViewClient(new WebViewClient() {
            @Override public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                Uri to = request.getUrl();
                return request.isForMainFrame() && !to.toString().startsWith(HOME);
            }

            /** Android may close the page when the phone runs out of memory. Without this the whole app would close. */
            @Override public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail detail) {
                if (view == page) page = null;
                view.destroy();
                nativeHeard("gone", "");
                return true;
            }
        });
        try (InputStream in = app.getAssets().open("player.html")) {
            // Older Androids can't read a whole file at once.
            byte[] html = new byte[in.available()];
            new DataInputStream(in).readFully(html);
            page.loadDataWithBaseURL(HOME, new String(html, StandardCharsets.UTF_8).replace("{NAME}", name), "text/html", "utf-8", null);
        } catch (IOException e) {
            Log.e(TAG, "web player page", e);
        }
    }
}
