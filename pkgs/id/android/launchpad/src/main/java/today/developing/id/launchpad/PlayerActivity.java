package today.developing.id.launchpad;

import android.annotation.SuppressLint;
import android.app.Activity;
import android.app.AlertDialog;
import android.content.Context;
import android.content.Intent;
import android.content.res.AssetManager;
import android.graphics.Bitmap;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.JsonReader;
import android.view.Gravity;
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
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;

import javax.net.ssl.HttpsURLConnection;

/** Runs the same first-party Roc modules and player as the hosted store, with device-local saves. */
public final class PlayerActivity extends Activity {
    private static final String APP = "offlineApp";
    private static final String FULLSCREEN = "fullscreen";
    private static volatile Set<String> bundledIds;
    private static final String TRAIL = "offlineTrail";
    private final NotebookFiles files = new NotebookFiles(this);
    private final NotebookExit exit = new NotebookExit();
    private boolean leaving;
    private AlertDialog confirmation;
    private PlayerHistory history;
    private Button options;
    private ViewerControls viewer;
    private WebView player;

    // The generated manifest is the allowlist. The network catalog, user uploads
    // and external links never become executable in the offline player.
    private static Set<String> bundledIds(AssetManager assets) {
        if (bundledIds != null) return bundledIds;
        Set<String> ids = new HashSet<>();
        String path = OfflineAssets.PATH;
        try (JsonReader json = new JsonReader(new InputStreamReader(
                assets.open(path + "catalog.json"), StandardCharsets.UTF_8))) {
            Set<String> modules = Collections.emptySet();
            if (!BuildConfig.PRIVATE_MODULES) {
                String[] files = assets.list(path + "apps");
                if (files != null) modules = new HashSet<>(Arrays.asList(files));
            }
            json.beginArray();
            while (json.hasNext()) {
                json.beginObject();
                while (json.hasNext()) {
                    if ("id".equals(json.nextName())) {
                        String id = json.nextString();
                        if (OfflineBundleStore.validId(id) &&
                                (BuildConfig.PRIVATE_MODULES || modules.contains(id + "-web.wasm"))) ids.add(id);
                    } else json.skipValue();
                }
                json.endObject();
            }
            json.endArray();
        } catch (IOException | IllegalStateException unavailable) {
            ids.clear();
        }
        bundledIds = Collections.unmodifiableSet(ids);
        return bundledIds;
    }

    private static Set<String> catalog(Context context) {
        if (!BuildConfig.PRIVATE_MODULES) return bundledIds(context.getAssets());
        Set<String> ids = new HashSet<>(new OfflineBundleStore(context.getFilesDir()).installedIds());
        ids.retainAll(bundledIds(context.getAssets()));
        return Collections.unmodifiableSet(ids);
    }

    public static boolean available(Context context, String id) {
        return id != null && bundledIds(context.getAssets()).contains(id);
    }

    public static void open(Context context, String id) {
        if (!available(context, id)) {
            Toast.makeText(context, "This app needs the online player.", Toast.LENGTH_SHORT).show();
            return;
        }
        if (!BuildConfig.PRIVATE_MODULES) {
            launch(context, id);
            return;
        }
        OfflineBundleStore store = new OfflineBundleStore(context.getFilesDir());
        if (!store.isInstalled(id)) {
            if (!(context instanceof Activity)) {
                Toast.makeText(context, "Open this app from Launchpad to download it for offline play.",
                        Toast.LENGTH_LONG).show();
                return;
            }
            Activity activity = (Activity) context;
            new AlertDialog.Builder(activity)
                    .setTitle("Download for offline play?")
                    .setMessage("Launchpad will save this app on your device so it can open without a network connection.")
                    .setNegativeButton("Cancel", null)
                    .setPositiveButton("Download", (dialog, which) -> download(activity, id))
                    .show();
            return;
        }
        launch(context, id);
    }

    private static void launch(Context context, String id) {
        Intent intent = new Intent(context, PlayerActivity.class).putExtra(APP, id);
        if (!(context instanceof Activity)) intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        context.startActivity(intent);
    }

    private static void download(Activity activity, String id) {
        android.app.ProgressDialog progress = new android.app.ProgressDialog(activity);
        progress.setMessage("Downloading offline app…");
        progress.setCancelable(false);
        progress.show();
        Handler main = new Handler(Looper.getMainLooper());
        new Thread(() -> {
            String problem = null;
            HttpsURLConnection request = null;
            try {
                URL url = OfflineBundleStore.downloadUrl(id);
                request = (HttpsURLConnection) url.openConnection();
                request.setInstanceFollowRedirects(false);
                request.setConnectTimeout(7500);
                request.setReadTimeout(30000);
                request.setUseCaches(false);
                request.setRequestProperty("Accept", "application/wasm");
                if (request.getResponseCode() != 200) throw new IOException("Module download unavailable");
                try (InputStream input = request.getInputStream()) {
                    new OfflineBundleStore(activity.getFilesDir()).install(id, input);
                }
            } catch (IOException | RuntimeException unavailable) {
                problem = "Could not download this offline app. Check your connection and try again.";
            } finally {
                if (request != null) request.disconnect();
            }
            final String result = problem;
            main.post(() -> {
                if (activity.isDestroyed()) return;
                if (progress.isShowing()) progress.dismiss();
                if (activity.isFinishing()) return;
                if (result == null) launch(activity, id);
                else Toast.makeText(activity, result, Toast.LENGTH_LONG).show();
            });
        }, "launchpad-offline-module-download").start();
    }

    @Override @SuppressLint("SetJavaScriptEnabled")
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        history = new PlayerHistory(catalog(this), getIntent().getStringExtra(APP),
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
        WebSettings settings = player.getSettings();
        settings.setAllowContentAccess(false);
        settings.setAllowFileAccess(false);
        settings.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
        settings.setCacheMode(WebSettings.LOAD_NO_CACHE);
        settings.setDomStorageEnabled(true);
        settings.setJavaScriptEnabled(true);
        player.setWebChromeClient(new WebChromeClient() {
            @Override public void onShowCustomView(View view, CustomViewCallback callback) {
                viewer.showCustom(view, callback);
            }

            @Override public void onHideCustomView() { viewer.hideCustom(); }
        });
        player.setWebViewClient(new BundleClient(getAssets(), catalog(this),
                new OfflineBundleStore(getFilesDir())));
        player.setNetworkAvailable(false);
        player.loadUrl(OfflineAssets.page(id));
        // A saved fullscreen flag from before recreation wins over the
        // start-full preference; with no saved state the preference decides.
        viewer.restoreInitial(state != null && state.containsKey(FULLSCREEN)
                ? state.getBoolean(FULLSCREEN) : null);
        if (Build.VERSION.SDK_INT >= 33)
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                    android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT, this::back);
    }

    @Override protected void onSaveInstanceState(Bundle out) {
        out.putStringArrayList(TRAIL, history.snapshot());
        out.putBoolean(FULLSCREEN, viewer != null && viewer.isFull());
        super.onSaveInstanceState(out);
    }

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
        if (confirmation != null) confirmation.dismiss();
        confirmation = null;
        leaving = false;
    }

    private void previousApp() {
        String previous = history.previous();
        if (previous == null || player == null) finish();
        else {
            files.detach();
            options.setEnabled(false);
            player.loadUrl(OfflineAssets.page(previous));
        }
    }

    private void account() {
        new AlertDialog.Builder(this).setTitle("Your app account")
                .setMessage("Offline play uses local saves, even when you’re signed in to Launchpad. "
                        + "Open your account online to check your ID, sign in or switch IDs. "
                        + "Close that view to return here.")
                .setPositiveButton("Open account", (d, w) -> HostedActivity.open(this, HostedActivity.ACCOUNT))
                .setNegativeButton("Cancel", null).show();
    }

    private void more() {
        if (player == null) return;
        String path = history.browserPath(player.getUrl());
        if (path == null) return;
        new AlertDialog.Builder(this).setTitle("Offline · Local saves")
                .setItems(new String[]{"Open live in Launchpad", "Open in browser", "View settings", "Appearance"},
                        (d, which) -> {
                            if (which == 2) viewer.settings();
                            else if (which == 3) HostedActivity.open(this, HostedLinks.APPEARANCE);
                            else handoff(path, which == 0);
                        })
                .setNegativeButton("Cancel", null).show();
    }

    private void handoff(String path, boolean inApp) {
        new AlertDialog.Builder(this)
                .setTitle(inApp ? "Open the live edition?" : "Open in your browser?")
                .setMessage((inApp ? "Live uses your Launchpad account. " : "Your browser has a separate sign-in. ")
                        + "Offline saves stay on this device. Close the online view to return here.")
                .setNegativeButton("Stay here", null)
                .setPositiveButton(inApp ? "Open live" : "Open page", (dialog, which) -> {
                    if (player == null || !path.equals(history.browserPath(player.getUrl()))) return;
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
        private final OfflineBundleStore bundles;

        BundleClient(AssetManager assets, Set<String> ids, OfflineBundleStore bundles) {
            this.assets = assets;
            this.ids = ids;
            this.bundles = bundles;
        }

        @Override public void onPageStarted(WebView view, String url, Bitmap favicon) {
            cancelExit();
            files.detach();
            options.setEnabled(false);
        }

        @Override public void onPageFinished(WebView view, String url) {
            if (view != player || url == null || !url.equals(view.getUrl()) || !history.visit(url)) return;
            // Keep app-only history in the shell, not the WebView's full URL list.
            view.clearHistory();
            options.setEnabled(true);
            files.attach(view, url);
            NativeAppearance.offline(player);
        }

        @Override public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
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
            String path = OfflineAssets.resolve(request.getUrl().toString(), request.isForMainFrame(), ids);
            if (path != null && "GET".equals(request.getMethod())) {
                try {
                    InputStream content = BuildConfig.PRIVATE_MODULES && path.endsWith(".wasm")
                            ? bundles.openAssetPath(path) : assets.open(path);
                    if (content == null) throw new IOException("Offline module is not installed");
                    if (path.endsWith("player.css")) {
                        // Browser-only downloads, file transfers and public deal URLs
                        // have no destination in this local origin. Preserve local slots.
                        String css = "\n#offline,.shelf-download,#deal,#copy-backup,#copy-actions>p,"
                                + "#copy-actions>p+.row,body:not([data-notebook-files=ready]) "
                                + ".nb-files>button:not(:first-child){display:none!important}\n";
                        content = new SequenceInputStream(content,
                                new ByteArrayInputStream(css.getBytes(StandardCharsets.UTF_8)));
                    }
                    Map<String, String> headers = new HashMap<>();
                    headers.put("Content-Security-Policy", "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; "
                            + "connect-src 'self'; style-src 'self'; worker-src 'none'; form-action 'none'; "
                            + "base-uri 'none'; frame-ancestors 'none'");
                    headers.put("X-Content-Type-Options", "nosniff");
                    headers.put("Cache-Control", "no-store");
                    return new WebResourceResponse(OfflineAssets.mime(path), path.endsWith(".wasm") ? null : "UTF-8",
                            200, "OK", headers, content);
                } catch (IOException missing) {
                    // Missing or incomplete APK. Never fall back to a remote copy.
                }
            }
            return new WebResourceResponse("text/plain", "UTF-8", 404, "Not found",
                    Collections.emptyMap(), new ByteArrayInputStream(new byte[0]));
        }

        @Override public void onReceivedError(WebView view, WebResourceRequest request, WebResourceError error) {
            if (request.isForMainFrame()) unavailable();
        }

        @Override public void onReceivedHttpError(WebView view, WebResourceRequest request,
                                                  WebResourceResponse response) {
            // A missing static module prevents start() from ever running.
            // Gallery thumbnails, unlike the player module graph, are optional.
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
        if (player != null) player.onPause();
        super.onPause();
    }

    @Override protected void onResume() {
        super.onResume();
        NativeAppearance.apply(this);
        if (player != null) {
            player.onResume();
            NativeAppearance.offline(player);
            viewer.resume();
        }
    }

    private void destroyPlayer() {
        cancelExit();
        files.destroy();
        if (player == null) return;
        viewer.exit();
        if (player.getParent() instanceof ViewGroup) ((ViewGroup) player.getParent()).removeView(player);
        player.destroy();
        player = null;
    }

    @Override protected void onDestroy() {
        destroyPlayer();
        super.onDestroy();
    }
}
