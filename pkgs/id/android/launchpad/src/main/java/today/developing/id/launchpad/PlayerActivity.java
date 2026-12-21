package today.developing.id.launchpad;

import android.annotation.SuppressLint;
import android.app.Activity;
import android.app.AlertDialog;
import android.content.Context;
import android.content.Intent;
import android.content.res.AssetManager;
import android.graphics.Bitmap;
import android.os.Bundle;
import android.util.JsonReader;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.SequenceInputStream;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;

/** Runs the same first-party Roc modules and player as the hosted store, with device-local saves. */
public final class PlayerActivity extends Activity {
    private static final String APP = "offlineApp";
    private static final String FULLSCREEN = "fullscreen";
    private static volatile Set<String> installed;
    private static final String TRAIL = "offlineTrail";
    private static final byte[] OFFLINE_CSS_BYTES = (
            "\n#offline,.shelf-download,#deal,#copy-backup,#copy-actions>p,"
                    + "#copy-actions>p+.row,body:not([data-notebook-files=ready]) "
                    + ".nb-files>button:not(:first-child){display:none!important}\n")
            .getBytes(StandardCharsets.UTF_8);
    private static final Map<String, String> ASSET_HEADERS;

    static {
        Map<String, String> headers = new HashMap<>(4);
        headers.put("Content-Security-Policy", "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; "
                + "connect-src 'self'; style-src 'self'; worker-src 'none'; form-action 'none'; "
                + "base-uri 'none'; frame-ancestors 'none'");
        headers.put("X-Content-Type-Options", "nosniff");
        headers.put("Cache-Control", "no-store");
        ASSET_HEADERS = Collections.unmodifiableMap(headers);
    }
    private final NotebookFiles files = new NotebookFiles(this);
    private final NotebookExit exit = new NotebookExit();
    private boolean leaving;
    private AlertDialog confirmation;
    private PlayerHistory history;
    private Button options;
    private ViewerControls viewer;
    private LaunchpadAudio audio;
    private AudioBridge audioBridge;
    private GamepadBridge gamepad;
    private Object backCallback;
    private WebView player;

    // Match the generated player manifest against files actually included in the APK.
    // The network catalog, user uploads and external links never become executable here.
    private static Set<String> catalog(AssetManager assets) {
        if (installed != null) return installed;
        Set<String> ids = new HashSet<>();
        String path = OfflineAssets.PATH;
        try (JsonReader json = new JsonReader(new InputStreamReader(
                assets.open(path + "catalog.json"), StandardCharsets.UTF_8))) {
            String[] names = assets.list(path + "apps");
            if (names == null) return Collections.emptySet();
            Set<String> modules = new HashSet<>(Arrays.asList(names));
            json.beginArray();
            while (json.hasNext()) {
                json.beginObject();
                while (json.hasNext()) {
                    if ("id".equals(json.nextName())) {
                        String id = json.nextString();
                        if (modules.contains(id + "-web.wasm")) ids.add(id);
                    } else json.skipValue();
                }
                json.endObject();
            }
            json.endArray();
        } catch (IOException | IllegalStateException unavailable) {
            ids.clear();
        }
        installed = Collections.unmodifiableSet(ids);
        return installed;
    }

    public static boolean available(Context context, String id) {
        if (context == null || id == null) return false;
        Set<String> ids = catalog(context.getAssets());
        return ids.contains(id) && OfflineAssets.resolve(OfflineAssets.page(id), true, ids) != null;
    }

    public static void open(Context context, String id) {
        if (context == null) return;
        if (!available(context, id)) {
            Toast.makeText(context, "This app needs the online player.", Toast.LENGTH_SHORT).show();
            return;
        }
        Intent intent = new Intent(context, PlayerActivity.class).putExtra(APP, id);
        if (!(context instanceof Activity)) intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        context.startActivity(intent);
    }

    @Override @SuppressLint("SetJavaScriptEnabled")
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        Intent launch = getIntent();
        history = new PlayerHistory(catalog(getAssets()), launch == null ? null : launch.getStringExtra(APP),
                state == null ? null : state.getStringArrayList(TRAIL));
        String id = history.current();
        if (!available(this, id)) {
            unavailable();
            return;
        }

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(0xff101922);
        LinearLayout bar = new LinearLayout(this);
        bar.setGravity(Gravity.CENTER_VERTICAL);
        TextView status = new TextView(this);
        status.setText("Offline\nLocal saves");
        status.setTextColor(0xff70e1c2);
        status.setGravity(Gravity.CENTER);
        status.setTextSize(13);
        bar.addView(status, new LinearLayout.LayoutParams(0, -2, 1.5f));
        ViewerControls.action(bar, "App ID", 1.25f, this::account);
        ViewerControls.action(bar, "Full", 1, () -> viewer.expand()).setContentDescription("Full screen");
        options = ViewerControls.action(bar, "More", 1, this::more);
        options.setEnabled(false);
        ViewerControls.action(bar, "Close", 1, () -> beforeLeaving(this::finish));
        root.addView(bar, new LinearLayout.LayoutParams(-1, -2));
        try {
            player = new WebView(this);
        } catch (RuntimeException missingWebView) {
            unavailable();
            return;
        }
        player.setBackgroundColor(0xff101922);
        root.addView(player, new LinearLayout.LayoutParams(-1, 0, 1));
        setContentView(root);
        Edges.apply(root);

        viewer = new ViewerControls(this, root, bar, player);
        audio = new LaunchpadAudio(this);
        audioBridge = new AudioBridge(this, audio);
        gamepad = new GamepadBridge(player);
        WebSettings settings = player.getSettings();
        settings.setAllowContentAccess(false);
        settings.setAllowFileAccess(false);
        settings.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
        settings.setCacheMode(WebSettings.LOAD_NO_CACHE);
        settings.setDomStorageEnabled(true);
        settings.setJavaScriptEnabled(true);
        settings.setMediaPlaybackRequiresUserGesture(false);
        player.setWebChromeClient(new WebChromeClient() {
            @Override public void onShowCustomView(View view, CustomViewCallback callback) {
                viewer.showCustom(view, callback);
            }

            @Override public void onHideCustomView() { viewer.hideCustom(); }
        });
        player.setWebViewClient(new BundleClient(getAssets(), catalog(getAssets())));
        player.setNetworkAvailable(false);
        player.loadUrl(OfflineAssets.page(id));
        // A saved fullscreen flag from before recreation wins over the
        // start-full preference; with no saved state the preference decides.
        viewer.restoreInitial(state != null && state.containsKey(FULLSCREEN)
                ? state.getBoolean(FULLSCREEN) : null);
        backCallback = ViewerControls.registerBackCallback(this, this::back);
    }

    @Override protected void onSaveInstanceState(Bundle out) {
        if (history != null) out.putStringArrayList(TRAIL, history.snapshot());
        out.putBoolean(FULLSCREEN, viewer != null && viewer.isFull());
        super.onSaveInstanceState(out);
    }

    @Override public boolean dispatchKeyEvent(KeyEvent event) {
        if (gamepad != null && player != null && gamepad.handleKeyEvent(event)) return true;
        return super.dispatchKeyEvent(event);
    }

    @Override public boolean dispatchGenericMotionEvent(MotionEvent event) {
        if (gamepad != null && player != null && gamepad.handleMotionEvent(event)) return true;
        return super.dispatchGenericMotionEvent(event);
    }

    // Fallback for API 26-32 (and API 33-35 when manifest predictive-back opt-in is absent).
    // androidx.activity is not a dependency, so API 33+ uses OnBackInvokedCallback directly.
    @SuppressWarnings("deprecation")
    @Override public void onBackPressed() { back(); }

    private void back() {
        if (viewer != null && viewer.exit()) return;
        beforeLeaving(this::previousApp);
    }

    private void beforeLeaving(Runnable action) {
        if (leaving || isFinishing() || isDestroyed()) return;
        if (player == null || !NotebookDocument.accepts(player.getUrl())) {
            action.run();
            return;
        }
        leaving = true;
        long token = exit.begin();
        player.postDelayed(() -> checked(token, null, action), 900);
        try {
            player.evaluateJavascript(NotebookExit.CLEAN, result -> checked(token, result, action));
        } catch (RuntimeException unavailable) {
            checked(token, null, action);
        }
    }

    private void checked(long token, String value, Runnable action) {
        NotebookExit.Decision decision = exit.result(token, value);
        if (decision == NotebookExit.Decision.IGNORE) return;
        if (isDestroyed() || isFinishing() || player == null || !NotebookDocument.accepts(player.getUrl())) {
            leaving = false;
            return;
        }
        if (decision == NotebookExit.Decision.LEAVE) {
            leaving = false;
            action.run();
            return;
        }
        confirmation = new AlertDialog.Builder(this)
                .setTitle("Leave this notebook?")
                .setMessage("Unsaved edits may be lost. Keep editing to save your work first.")
                .setNegativeButton("Keep editing", null)
                .setPositiveButton("Leave", (dialog, which) -> {
                    if (dialog == confirmation && player != null && NotebookDocument.accepts(player.getUrl()))
                        action.run();
                })
                .setOnDismissListener(dialog -> {
                    if (dialog == confirmation) {
                        confirmation = null;
                        leaving = false;
                    }
                }).show();
    }

    private void cancelExit() {
        exit.cancel();
        if (confirmation != null && confirmation.isShowing()) {
            try {
                confirmation.dismiss();
            } catch (IllegalArgumentException detached) {
                // Window already detached during teardown.
            }
        }
        confirmation = null;
        leaving = false;
    }

    private void previousApp() {
        String previous = history == null ? null : history.previous();
        if (previous == null || player == null) finish();
        else {
            files.detach();
            if (options != null) options.setEnabled(false);
            player.loadUrl(OfflineAssets.page(previous));
        }
    }

    private void account() {
        if (isFinishing() || isDestroyed()) return;
        new AlertDialog.Builder(this).setTitle("Your app account")
                .setMessage("Offline play uses local saves, even when you’re signed in to Launchpad. "
                        + "Open your account online to check your ID, sign in or switch IDs. "
                        + "Close that view to return here.")
                .setPositiveButton("Open account", (d, w) -> HostedActivity.open(this, HostedActivity.ACCOUNT))
                .setNegativeButton("Cancel", null).show();
    }

    private void more() {
        if (isFinishing() || isDestroyed() || player == null || history == null) return;
        String path = history.browserPath(player.getUrl());
        if (path == null) return;
        AlertDialog menu = new AlertDialog.Builder(this).setTitle("Offline · Local saves")
                .setItems(new String[]{"Open live in Launchpad", "Open in browser", "Sound & music",
                                "View settings", "Appearance"},
                        (d, which) -> {
                            if (which == 2 && viewer != null) viewer.audioSettings(audioBridge, audio);
                            else if (which == 3 && viewer != null) viewer.settings();
                            else if (which == 4) HostedActivity.open(this, HostedLinks.APPEARANCE);
                            else if (which == 0 || which == 1) handoff(path, which == 0);
                        })
                .setNegativeButton("Cancel", null).create();
        menu.setOnDismissListener(dialog -> {
            if (viewer != null) viewer.menuClosed();
        });
        if (viewer != null) viewer.menuOpened();
        menu.show();
    }

    private void handoff(String path, boolean inApp) {
        if (isFinishing() || isDestroyed()) return;
        new AlertDialog.Builder(this)
                .setTitle(inApp ? "Open the live edition?" : "Open in your browser?")
                .setMessage((inApp ? "Live uses your Launchpad account. " : "Your browser has a separate sign-in. ")
                        + "Offline saves stay on this device. Close the online view to return here.")
                .setNegativeButton("Stay here", null)
                .setPositiveButton(inApp ? "Open live" : "Open page", (dialog, which) -> {
                    if (player == null || history == null || !path.equals(history.browserPath(player.getUrl()))) return;
                    if (inApp) HostedActivity.open(this, Catalog.ORIGIN + path);
                    else HostedActivity.externalBrowser(this, Catalog.ORIGIN + path);
                }).show();
    }

    @Override protected void onActivityResult(int request, int result, Intent data) {
        if (!files.result(request, result, data)) super.onActivityResult(request, result, data);
    }

    private void unavailable() {
        if (isFinishing() || isDestroyed()) return;
        Toast.makeText(this, "Offline player unavailable. Try opening online or updating Android System WebView.",
                Toast.LENGTH_LONG).show();
        finish();
    }

    private final class BundleClient extends WebViewClient {
        private final AssetManager assets;
        private final Set<String> ids;

        BundleClient(AssetManager assets, Set<String> ids) {
            this.assets = assets;
            this.ids = ids;
        }

        @Override public void onPageStarted(WebView view, String url, Bitmap favicon) {
            cancelExit();
            files.detach();
            if (audioBridge != null) audioBridge.detach();
            if (gamepad != null) gamepad.resetMotionCache();
            options.setEnabled(false);
        }

        @Override public void onPageFinished(WebView view, String url) {
            if (view != player || url == null || !url.equals(view.getUrl()) || !history.visit(url)) return;
            // Keep app-only history in the shell, not the WebView's full URL list.
            view.clearHistory();
            options.setEnabled(true);
            files.attach(view, url);
            if (audioBridge != null) audioBridge.attach(view, url);
            NativeAppearance.offline(player);
        }

        @Override public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
            if (request == null || request.getUrl() == null) return true;
            String url = request.getUrl().toString();
            if (!request.isForMainFrame() || !"GET".equals(request.getMethod())
                    || OfflineAssets.resolve(url, true, ids) == null) return true;
            if (NotebookDocument.accepts(view.getUrl()) && !url.equals(view.getUrl())) {
                // Defer the navigation while the current document is still visible.
                beforeLeaving(() -> view.loadUrl(url));
                return true;
            }
            return false;
        }

        @Override public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
            // Returning null delegates to the network. Always answer, including missing files.
            String path = request == null || request.getUrl() == null ? null
                    : OfflineAssets.resolve(request.getUrl().toString(), request.isForMainFrame(), ids);
            if (path != null && "GET".equals(request.getMethod())) {
                try {
                    InputStream content = assets.open(path);
                    if (path.endsWith("player.css")) {
                        // Browser-only downloads, file transfers and public deal URLs
                        // have no destination in this local origin. Preserve local slots.
                        content = new SequenceInputStream(content, new ByteArrayInputStream(OFFLINE_CSS_BYTES));
                    }
                    return new WebResourceResponse(OfflineAssets.mime(path), path.endsWith(".wasm") ? null : "UTF-8",
                            200, "OK", ASSET_HEADERS, content);
                } catch (IOException missing) {
                    // Missing or incomplete APK. Never fall back to a remote copy.
                }
            }
            return new WebResourceResponse("text/plain", "UTF-8", 404, "Not found",
                    Collections.emptyMap(), new ByteArrayInputStream(new byte[0]));
        }

        @Override public void onReceivedError(WebView view, WebResourceRequest request, WebResourceError error) {
            if (request != null && request.isForMainFrame()) unavailable();
        }

        @Override public void onReceivedHttpError(WebView view, WebResourceRequest request,
                                                  WebResourceResponse response) {
            // A missing static module prevents start() from ever running.
            // Gallery thumbnails, unlike the player module graph, are optional.
            if (request == null || request.getUrl() == null) return;
            String path = request.getUrl().getPath();
            if (request.isForMainFrame() || (path != null && path.endsWith(".mjs")
                    && !path.endsWith("/club/openings.mjs"))) unavailable();
        }

        @Override public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail detail) {
            destroyPlayer();
            unavailable();
            return true;
        }
    }

    @Override protected void onPause() {
        if (audio != null) audio.pause();
        if (gamepad != null) gamepad.resetMotionCache();
        if (player != null) player.onPause();
        super.onPause();
    }

    @Override protected void onResume() {
        super.onResume();
        if (audio != null) audio.resume();
        NativeAppearance.apply(this);
        if (player != null) {
            player.onResume();
            NativeAppearance.offline(player);
            if (viewer != null) viewer.resume();
        }
    }

    private void destroyPlayer() {
        cancelExit();
        files.destroy();
        if (audioBridge != null) audioBridge.detach();
        if (gamepad != null) gamepad.setWebView(null);
        if (player == null) return;
        if (viewer != null) viewer.exit();
        if (player.getParent() instanceof ViewGroup) ((ViewGroup) player.getParent()).removeView(player);
        player.destroy();
        player = null;
    }

    @Override protected void onDestroy() {
        ViewerControls.unregisterBackCallback(this, backCallback);
        backCallback = null;
        destroyPlayer();
        if (audio != null) audio.release();
        super.onDestroy();
    }
}
