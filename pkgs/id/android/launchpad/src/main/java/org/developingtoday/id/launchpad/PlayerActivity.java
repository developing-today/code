package org.developingtoday.id.launchpad;

import android.annotation.SuppressLint;
import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.content.res.AssetManager;
import android.os.Bundle;
import android.util.JsonReader;
import android.view.Gravity;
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
    private static volatile Set<String> installed;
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
        return id != null && OfflineAssets.resolve(OfflineAssets.page(id), true, catalog(context.getAssets())) != null
                && catalog(context.getAssets()).contains(id);
    }

    public static void open(Context context, String id) {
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
        String id = getIntent().getStringExtra(APP);
        if (!available(this, id)) {
            unavailable();
            return;
        }

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(0xff101922);
        LinearLayout bar = new LinearLayout(this);
        bar.setGravity(Gravity.CENTER_VERTICAL);
        int spacing = Math.round(12 * getResources().getDisplayMetrics().density);
        bar.setPadding(spacing, 0, spacing, 0);
        TextView status = new TextView(this);
        status.setText("Offline  ·  Saves on this device");
        status.setTextColor(0xff70e1c2);
        status.setTextSize(14);
        bar.addView(status, new LinearLayout.LayoutParams(0, -2, 1));
        Button close = new Button(this);
        close.setText("Close");
        close.setOnClickListener(v -> finish());
        bar.addView(close);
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

        WebSettings settings = player.getSettings();
        settings.setAllowContentAccess(false);
        settings.setAllowFileAccess(false);
        settings.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
        settings.setCacheMode(WebSettings.LOAD_NO_CACHE);
        settings.setDomStorageEnabled(true);
        settings.setJavaScriptEnabled(true);
        player.setWebChromeClient(new WebChromeClient()); // Standard confirmation prompts for saves.
        player.setWebViewClient(new BundleClient(getAssets(), catalog(getAssets())));
        player.setNetworkAvailable(false);
        player.loadUrl(OfflineAssets.page(id));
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

        @Override public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
            return !request.isForMainFrame() || !"GET".equals(request.getMethod())
                    || OfflineAssets.resolve(request.getUrl().toString(), true, ids) == null;
        }

        @Override public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
            // Returning null delegates to the network. Always answer, including missing files.
            String path = OfflineAssets.resolve(request.getUrl().toString(), request.isForMainFrame(), ids);
            if (path != null && "GET".equals(request.getMethod())) {
                try {
                    InputStream content = assets.open(path);
                    if (path.endsWith("player.css")) {
                        // Browser-only downloads, file transfers and public deal URLs
                        // have no destination in this local origin. Preserve local slots.
                        String css = "\n#offline,.shelf-download,#deal,#copy-backup,#copy-actions>p,"
                                + "#copy-actions>p+.row,.nb-files>button:not(:first-child){display:none!important}\n";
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
        if (player != null) player.onResume();
    }

    private void destroyPlayer() {
        if (player == null) return;
        if (player.getParent() instanceof ViewGroup) ((ViewGroup) player.getParent()).removeView(player);
        player.destroy();
        player = null;
    }

    @Override protected void onDestroy() {
        destroyPlayer();
        super.onDestroy();
    }
}
