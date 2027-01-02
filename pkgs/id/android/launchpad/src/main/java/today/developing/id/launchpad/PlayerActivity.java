package today.developing.id.launchpad;

import android.annotation.SuppressLint;
import android.app.Activity;
import android.app.AlertDialog;
import android.content.Context;
import android.content.Intent;
import android.content.res.AssetManager;
import android.graphics.Bitmap;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.JsonReader;
import android.util.JsonToken;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.WebChromeClient;
import android.webkit.WebMessage;
import android.webkit.WebMessagePort;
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
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FilterInputStream;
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
import java.util.TreeMap;
import java.util.concurrent.atomic.AtomicBoolean;

import javax.net.ssl.HttpsURLConnection;

/** Runs the same first-party Roc modules and player as the hosted store, with a local offline cache. */
public final class PlayerActivity extends Activity {
    private static final String APP = "offlineApp";
    private static final String FULLSCREEN = "fullscreen";
    private static final AtomicBoolean REFRESHING = new AtomicBoolean(false);
    private static volatile BundledCatalog bundledCatalog;
    private static final String TRAIL = "offlineTrail";
    private static final byte[] OFFLINE_CSS_BYTES = (
            "\n.shelf-download,#offline,#deal,#copy-backup,#copy-actions>p,"
                    + "#copy-actions>p+.row,body:not([data-notebook-files=ready]) "
                    + ".nb-files>button:not(:first-child){display:none!important}\n")
            .getBytes(StandardCharsets.UTF_8);
    private static final Map<String, String> ASSET_HEADERS;

    static {
        Map<String, String> headers = new HashMap<>(4);
        headers.put("Content-Security-Policy", "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; "
                + "connect-src 'self' blob:; style-src 'self'; worker-src 'none'; form-action 'none'; "
                + "base-uri 'none'; frame-ancestors 'none'");
        headers.put("X-Content-Type-Options", "nosniff");
        headers.put("Cache-Control", "no-store");
        ASSET_HEADERS = Collections.unmodifiableMap(headers);
    }

    private static final class BundledCatalog {
        final Set<String> ids;
        final Map<String, String> digests;

        BundledCatalog(Set<String> ids, Map<String, String> digests) {
            this.ids = Collections.unmodifiableSet(ids);
            this.digests = Collections.unmodifiableMap(digests);
        }
    }
    private final NotebookFiles files = new NotebookFiles(this);
    private AppDownloads downloads;
    private final NotebookExit exit = new NotebookExit();
    private boolean leaving;
    private boolean errorDialogShowing;
    private AlertDialog errorDialog;
    private AlertDialog confirmation;
    private PlayerHistory history;
    private Button options;
    private ViewerControls viewer;
    private LaunchpadAudio audio;
    private AudioBridge audioBridge;
    private final PermissionAdmission permissions = new PermissionAdmission(this::runOnUiThread);
    private boolean resumed;
    private PermissionReader permissionReader;

    // The private host provides one end of an already private channel.
    // Never listen on window, an intent or a JavaScript interface for tickets.
    PermissionReader bindPermissionReader(WebMessagePort port, String app, String publisher,
            String build, String slug, PermissionAdmission.Owner owner) {
        if (Looper.myLooper() != Looper.getMainLooper() || !resumed || !hasWindowFocus() ||
                player == null || !player.isAttachedToWindow() || !OfflineAssets.isValidId(slug) ||
                !OfflineAssets.page(slug).equals(player.getUrl()) || port == null || owner == null)
            throw new IllegalStateException("No active admitted player");
        closePermissionReader();
        PermissionReader reader = new PermissionReader(app, publisher, build, slug, owner,
                this::admitPermissions, finished -> {
                    if (permissionReader == finished) permissionReader = null;
                    try { port.postMessage(new WebMessage("closed")); } catch (RuntimeException ignored) {}
                    try { port.close(); } catch (RuntimeException ignored) {}
                });
        permissionReader = reader;
        try {
            port.setWebMessageCallback(new WebMessagePort.WebMessageCallback() {
                @Override public void onMessage(WebMessagePort sender, WebMessage message) {
                    if (sender != port || permissionReader != reader) return;
                    try {
                        reader.receive(message.getData());
                    } catch (RuntimeException invalid) {
                        reader.close();
                    }
                }
            });
            return reader;
        } catch (RuntimeException unavailable) {
            reader.close();
            throw unavailable;
        }
    }

    private void closePermissionReader() {
        PermissionReader reader = permissionReader;
        permissionReader = null;
        if (reader != null) reader.close();
    }

    // The private reader calls this after admission and module load.
    // Ordinary offline navigation never installs a permission channel.
    PermissionAdmission.Session admitPermissions(PermissionAdmission.Request request) {
        return admitPermissions(request, () -> {});
    }

    private PermissionAdmission.Session admitPermissions(PermissionAdmission.Request request, Runnable released) {
        if (Looper.myLooper() != Looper.getMainLooper() || !hasWindowFocus())
            throw new IllegalStateException("No active admitted player");
        return permissions.admit(request, () -> {
            if (!resumed || player == null || history == null || !request.slug.equals(history.current()))
                return null;
            return player.getUrl();
        }, session -> {
            PermissionDialog dialog = new PermissionDialog(this, player, session,
                    () -> { if (viewer != null) viewer.exitForSystemPrompt(); });
            return () -> {
                try { dialog.close(); }
                finally { released.run(); }
            };
        });
    }

    private GamepadBridge gamepad;
    private Object backCallback;
    private WebView player;

    // The generated manifest is the allowlist. The network catalog, user uploads
    // and external links never become executable in the offline player.
    private static BundledCatalog loadBundledCatalog(AssetManager assets) {
        BundledCatalog cached = bundledCatalog;
        if (cached != null) return cached;
        Set<String> ids = new HashSet<>();
        Map<String, String> digests = new TreeMap<>();
        Set<String> poisonedDigests = new HashSet<>();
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
                boolean hasId = false;
                boolean idValid = false;
                String id = null;
                boolean hasWasmSha256 = false;
                boolean wasmSha256Conflict = false;
                String wasmSha256 = null;
                boolean hasSha256 = false;
                boolean sha256Conflict = false;
                String sha256 = null;
                while (json.hasNext()) {
                    String name = json.nextName();
                    if ("id".equals(name)) {
                        String value = readJsonStringOrSkip(json);
                        if (!hasId) {
                            hasId = true;
                            id = value;
                            idValid = value != null;
                        } else if (value == null || !value.equals(id)) {
                            idValid = false;
                            id = null;
                        }
                    } else if ("wasmSha256".equals(name)) {
                        String value = readJsonStringOrSkip(json);
                        if (!hasWasmSha256) {
                            hasWasmSha256 = true;
                            wasmSha256 = value;
                        } else if (value == null || !value.equals(wasmSha256)) {
                            wasmSha256Conflict = true;
                            wasmSha256 = null;
                        }
                    } else if ("sha256".equals(name)) {
                        String value = readJsonStringOrSkip(json);
                        if (!hasSha256) {
                            hasSha256 = true;
                            sha256 = value;
                        } else if (value == null || !value.equals(sha256)) {
                            sha256Conflict = true;
                            sha256 = null;
                        }
                    } else {
                        json.skipValue();
                    }
                }
                json.endObject();
                if (idValid && OfflineBundleStore.validId(id) &&
                        (BuildConfig.PRIVATE_MODULES || modules.contains(id + "-web.wasm"))) {
                    ids.add(id);
                    String digest = hasWasmSha256
                            ? (wasmSha256Conflict ? null : wasmSha256)
                            : (sha256Conflict ? null : sha256);
                    if (OfflineBundleDiff.isValidDigest(digest) && !poisonedDigests.contains(id)) {
                        String existing = digests.get(id);
                        if (existing == null) {
                            digests.put(id, digest);
                        } else if (!OfflineBundleDiff.digestsEqual(existing, digest)) {
                            digests.remove(id);
                            poisonedDigests.add(id);
                        }
                    }
                }
            }
            json.endArray();
        } catch (IOException | IllegalStateException unavailable) {
            ids.clear();
            digests.clear();
        }
        cached = new BundledCatalog(ids, digests);
        bundledCatalog = cached;
        return cached;
    }

    private static String readJsonStringOrSkip(JsonReader json) throws IOException {
        if (json.peek() == JsonToken.STRING) return json.nextString();
        json.skipValue();
        return null;
    }

    private static Set<String> bundledIds(AssetManager assets) {
        return loadBundledCatalog(assets).ids;
    }

    private static Map<String, String> bundledDigests(AssetManager assets) {
        return loadBundledCatalog(assets).digests;
    }

    private static Set<String> catalog(Context context) {
        if (!BuildConfig.PRIVATE_MODULES) return bundledIds(context.getAssets());
        Set<String> ids = new HashSet<>(new OfflineBundleStore(context.getFilesDir()).installedIds());
        ids.retainAll(bundledIds(context.getAssets()));
        return Collections.unmodifiableSet(ids);
    }

    public static boolean available(Context context, String id) {
        if (context == null || id == null) return false;
        Set<String> ids = bundledIds(context.getAssets());
        return ids.contains(id) && OfflineAssets.resolve(OfflineAssets.page(id), true, ids) != null;
    }

    public static void open(Context context, String id) {
        if (context == null) return;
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
        final AssetManager assets = activity.getAssets();
        final File filesDir = activity.getFilesDir();
        Handler main = new Handler(Looper.getMainLooper());
        new Thread(() -> {
            String problem = null;
            HttpsURLConnection request = null;
            try {
                String expectedDigest = bundledDigests(assets).get(id);
                URL url = OfflineBundleStore.downloadUrl(id);
                request = (HttpsURLConnection) url.openConnection();
                request.setInstanceFollowRedirects(false);
                request.setConnectTimeout(7500);
                request.setReadTimeout(30000);
                request.setUseCaches(false);
                request.setRequestProperty("Accept", "application/wasm");
                if (request.getResponseCode() != 200) throw new IOException("Module download unavailable");
                OfflineBundleStore store = new OfflineBundleStore(filesDir);
                try (InputStream input = request.getInputStream()) {
                    if (OfflineBundleDiff.isValidDigest(expectedDigest)) {
                        store.installWithDigest(id, input, expectedDigest);
                    } else {
                        store.install(id, input);
                    }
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

    static void refreshInstalledOnReconnect(Context context) {
        if (context == null || !BuildConfig.PRIVATE_MODULES) return;
        if (!REFRESHING.compareAndSet(false, true)) return;
        Context appContext = context.getApplicationContext();
        if (appContext == null) appContext = context;
        final AssetManager assets = appContext.getAssets();
        final File filesDir = appContext.getFilesDir();
        try {
            new Thread(() -> {
                try {
                    OfflineBundleStore store = new OfflineBundleStore(filesDir);
                    if (store.installedIds().isEmpty()) return;
                    Set<String> allowedIds = bundledIds(assets);
                    if (allowedIds.isEmpty()) return;
                    String body = fetchCatalogJson();
                    if (body == null) return;
                    Map<String, String> remoteDigests = OfflineBundleRefresh.parseCatalogDigests(body);
                    if (remoteDigests.isEmpty()) return;
                    OfflineBundleRefresh.refreshInstalled(
                            store, remoteDigests, allowedIds, PlayerActivity::openModuleStream);
                } catch (IOException | RuntimeException unavailable) {
                    // Keep previously valid installed modules untouched when reconnect refresh fails.
                } finally {
                    REFRESHING.set(false);
                }
            }, "launchpad-offline-bundle-refresh").start();
        } catch (RuntimeException unavailable) {
            REFRESHING.set(false);
        }
    }

    private static String fetchCatalogJson() throws IOException {
        HttpsURLConnection request = null;
        try {
            URL url = new URL(OfflineBundleRefresh.CATALOG_URL);
            request = (HttpsURLConnection) url.openConnection();
            request.setInstanceFollowRedirects(false);
            request.setConnectTimeout(7500);
            request.setReadTimeout(12000);
            request.setUseCaches(false);
            request.setRequestProperty("Accept", "application/json");
            if (request.getResponseCode() != 200) return null;
            long contentLength = request.getContentLengthLong();
            if (contentLength > OfflineBundleRefresh.MAX_CATALOG_BYTES) return null;
            try (InputStream input = request.getInputStream()) {
                if (input == null) return null;
                byte[] bytes = readBounded(input, OfflineBundleRefresh.MAX_CATALOG_BYTES);
                return bytes == null ? null : new String(bytes, StandardCharsets.UTF_8);
            }
        } finally {
            if (request != null) request.disconnect();
        }
    }

    private static byte[] readBounded(InputStream input, int maxBytes) throws IOException {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buffer = new byte[8192];
        int total = 0;
        int read;
        while ((read = input.read(buffer)) != -1) {
            total += read;
            if (total > maxBytes) return null;
            out.write(buffer, 0, read);
        }
        return out.toByteArray();
    }

    private static InputStream openModuleStream(String id) throws IOException {
        HttpsURLConnection request = (HttpsURLConnection) OfflineBundleStore.downloadUrl(id).openConnection();
        try {
            request.setInstanceFollowRedirects(false);
            request.setConnectTimeout(7500);
            request.setReadTimeout(30000);
            request.setUseCaches(false);
            request.setRequestProperty("Accept", "application/wasm");
            if (request.getResponseCode() != 200) {
                throw new IOException("Module download unavailable");
            }
            InputStream raw = request.getInputStream();
            if (raw == null) {
                throw new IOException("Module download unavailable");
            }
            final HttpsURLConnection connection = request;
            return new FilterInputStream(raw) {
                @Override public void close() throws IOException {
                    try {
                        super.close();
                    } finally {
                        connection.disconnect();
                    }
                }
            };
        } catch (IOException | RuntimeException failure) {
            request.disconnect();
            throw failure;
        }
    }

    @Override @SuppressLint("SetJavaScriptEnabled")
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        Intent launch = getIntent();
        history = new PlayerHistory(catalog(this), launch == null ? null : launch.getStringExtra(APP),
                state == null ? null : state.getStringArrayList(TRAIL));
        String id = history.current();
        if (!available(this, id)) {
            unavailable(liveFallbackUrl(id, launch == null ? null : launch.getStringExtra(APP)), false);
            return;
        }

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(0xff101922);
        LinearLayout bar = new LinearLayout(this);
        bar.setGravity(Gravity.CENTER_VERTICAL);
        TextView status = new TextView(this);
        status.setText("Offline\nCached locally");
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
        downloads = new AppDownloads(this, true);
        WebSettings settings = player.getSettings();
        settings.setAllowContentAccess(false);
        settings.setAllowFileAccess(false);
        settings.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
        settings.setCacheMode(WebSettings.LOAD_NO_CACHE);
        settings.setDomStorageEnabled(true);
        settings.setJavaScriptEnabled(true);
        settings.setUserAgentString(settings.getUserAgentString() + " IDLaunchpadAndroid/1.0 IDOffline/1 IDBuild/"
                + BuildConfig.VERSION_CODE);
        settings.setMediaPlaybackRequiresUserGesture(false);
        player.setWebChromeClient(new WebChromeClient() {
            @Override public void onShowCustomView(View view, CustomViewCallback callback) {
                viewer.showCustom(view, callback);
            }

            @Override public void onHideCustomView() { viewer.hideCustom(); }
        });
        player.setWebViewClient(new BundleClient(getAssets(), catalog(this),
                new OfflineBundleStore(getFilesDir())));
        player.setDownloadListener((url, agent, disposition, type, length) -> {
            if (downloads != null) downloads.startHttp(url, agent, disposition, type, length);
        });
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

    // Fallback for API 26-32 (API 33+ dispatches via OnBackInvokedCallback with manifest opt-in).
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
            if (downloads != null) downloads.detach();
            if (options != null) options.setEnabled(false);
            player.loadUrl(OfflineAssets.page(previous));
        }
    }

    private void account() {
        if (isFinishing() || isDestroyed()) return;
        String cookie = "";
        try { cookie = GoogleSignIn.session(); } catch (RuntimeException ignored) {}
        final boolean signedIn = AccountBadge.wasSignedInForCookie(cookie);
        final String target = signedIn ? HostedLinks.PROFILE : HostedActivity.ACCOUNT;
        new AlertDialog.Builder(this).setTitle(signedIn ? "Your profile" : "Your app account")
                .setMessage("Offline mode caches saves on this device. Open online to sync automatically to Cloudflare, "
                        + "view your profile, and manage linked accounts. Close that view to return here.")
                .setPositiveButton(signedIn ? "Open profile" : "Open account", (d, w) -> HostedActivity.open(this, target))
                .setNegativeButton("Cancel", null).show();
    }

    static String appPageUrlForPath(String path) {
        if (path == null || path.isEmpty()) return Catalog.STORE;
        String fullUrl = Catalog.ORIGIN + path;
        String appId = CatalogRouting.extractPlayerAppId(fullUrl);
        if (appId == null) appId = CatalogRouting.extractListingId(fullUrl);
        if (appId == null && CatalogRouting.isSuperUrl(fullUrl)) appId = CatalogRouting.SUPER_ID;
        return appId != null ? Catalog.listingUrl(appId) : Catalog.STORE;
    }

    private void more() {
        if (isFinishing() || isDestroyed() || player == null || history == null) return;
        String path = history.browserPath(player.getUrl());
        if (path == null) return;
        final String appPageUrl = appPageUrlForPath(path);
        AlertDialog menu = new AlertDialog.Builder(this).setTitle("Offline · Cached locally")
                .setItems(new String[]{"App page", "Open live in Launchpad", "Open in browser", "Sound & music",
                                "View settings", "Appearance"},
                        (d, which) -> {
                            if (which == 0) HostedActivity.open(this, appPageUrl);
                            else if (which == 1 || which == 2) handoff(path, which == 1);
                            else if (which == 3 && viewer != null) viewer.audioSettings(audioBridge, audio);
                            else if (which == 4 && viewer != null) viewer.settings();
                            else if (which == 5) HostedActivity.open(this, HostedLinks.APPEARANCE);
                        })
                .setNegativeButton("Cancel", null).create();
        menu.show();
    }

    private void handoff(String path, boolean inApp) {
        if (isFinishing() || isDestroyed()) return;
        new AlertDialog.Builder(this)
                .setTitle(inApp ? "Open the live edition?" : "Open in your browser?")
                .setMessage((inApp ? "Live uses your Launchpad account and syncs automatically to Cloudflare. "
                        : "Your external browser keeps its own sign-in. ")
                        + "Offline edits stay cached on this device. Close the online view to return here.")
                .setNegativeButton("Stay here", null)
                .setPositiveButton(inApp ? "Open live" : "Open page", (dialog, which) -> {
                    if (player == null || history == null || !path.equals(history.browserPath(player.getUrl()))) return;
                    if (inApp) HostedActivity.open(this, Catalog.ORIGIN + path);
                    else HostedActivity.externalBrowser(this, Catalog.ORIGIN + path);
                }).show();
    }

    @Override protected void onActivityResult(int request, int result, Intent data) {
        if (downloads != null && downloads.result(request, result, data)) return;
        if (!files.result(request, result, data)) super.onActivityResult(request, result, data);
    }

    /** Pure helper building a validated hosted live fallback URL without touching HostedLinks. */
    static String liveFallbackUrl(String currentAppId, String fallbackAppOrUrl) {
        if (CatalogRouting.validId(currentAppId)) {
            return CatalogRouting.playerUrl(currentAppId, null);
        }
        if (CatalogRouting.validId(fallbackAppOrUrl)) {
            return CatalogRouting.playerUrl(fallbackAppOrUrl, null);
        }
        if (fallbackAppOrUrl != null) {
            String trustedHosted = CatalogRouting.ORIGIN + "/try/player/";
            String prefix = fallbackAppOrUrl.startsWith(trustedHosted) ? trustedHosted
                    : fallbackAppOrUrl.startsWith(OfflineAssets.ROOT) ? OfflineAssets.ROOT : null;
            if (prefix != null && fallbackAppOrUrl.length() > prefix.length()
                    && fallbackAppOrUrl.charAt(prefix.length()) == '?') {
                String query = fallbackAppOrUrl.substring(prefix.length() + 1);
                int hash = query.indexOf('#');
                if (hash >= 0) query = query.substring(0, hash);
                for (String param : query.split("&")) {
                    if (param.startsWith("app=")) {
                        String candidate = param.substring(4);
                        if (CatalogRouting.validId(candidate)) {
                            return CatalogRouting.playerUrl(candidate, null);
                        }
                        break;
                    }
                }
            }
        }
        return null;
    }

    private void unavailable() {
        unavailable(null, false);
    }

    private void unavailable(String liveUrl, boolean allowRetry) {
        if (isFinishing() || isDestroyed() || errorDialogShowing) return;
        final String retryApp = history == null ? null : history.current();
        final String initialRetryUrl = retryApp == null ? null : OfflineAssets.page(retryApp);
        final boolean canRetry = allowRetry && player != null && initialRetryUrl != null;
        if (liveUrl == null && !canRetry) {
            Toast.makeText(this, "Offline player unavailable. Try opening online or updating Android System WebView.",
                    Toast.LENGTH_LONG).show();
            finish();
            return;
        }
        errorDialogShowing = true;
        AlertDialog.Builder prompt = new AlertDialog.Builder(this)
                .setTitle("Could not open offline player")
                .setMessage("This offline copy could not load. Open the live version online, retry, or return to Launchpad.")
                .setNegativeButton("Back", (d, w) -> finish())
                .setOnCancelListener(d -> {
                    if (!canRetry || player == null) finish();
                })
                .setOnDismissListener(d -> {
                    if (d == errorDialog) errorDialog = null;
                    errorDialogShowing = false;
                });
        if (liveUrl != null) {
            prompt.setPositiveButton("Open Live", (d, w) -> {
                if (!HostedActivity.open(this, liveUrl)) {
                    Toast.makeText(this, "Unable to open this Launchpad page.", Toast.LENGTH_LONG).show();
                }
                finish();
            });
        }
        if (canRetry) {
            prompt.setNeutralButton("Retry", (d, w) -> {
                if (player != null && !isFinishing() && !isDestroyed()) {
                    String retryUrl = OfflineAssets.page(retryApp);
                    if (retryUrl != null) player.loadUrl(retryUrl);
                }
            });
        }
        errorDialog = prompt.show();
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
            closePermissionReader();
            permissions.navigate(view == player ? url : null);
            cancelExit();
            files.detach();
            if (downloads != null) downloads.detach();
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
            if (downloads != null) downloads.attach(view, url);
            if (audioBridge != null) audioBridge.attach(view, url);
            NativeAppearance.offline(player);
            if (viewer != null) viewer.syncLayoutToWeb();
        }

        @Override public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
            if (request == null || request.getUrl() == null) return true;
            String url = request.getUrl().toString();
            if (DownloadPolicy.isDownloadPath(url)) {
                Toast.makeText(PlayerActivity.this,
                        "Bundle download requires an online connection.", Toast.LENGTH_SHORT).show();
                return true;
            }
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
                    InputStream content = BuildConfig.PRIVATE_MODULES && path.endsWith(".wasm")
                            ? bundles.openAssetPath(path) : assets.open(path);
                    if (content == null) throw new IOException("Offline module is not installed");
                    if (path.endsWith(".wasm")) content = permissions.module(path, content);
                    if (path.endsWith("player.css")) {
                        // Hide HTTP shelf downloads (.shelf-download), browser-only file transfers,
                        // and public deal URLs that have no destination in offline mode.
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
            if (request != null && request.isForMainFrame()) {
                String current = history == null ? null : history.current();
                String reqUrl = request.getUrl() == null ? null : request.getUrl().toString();
                unavailable(liveFallbackUrl(current, reqUrl), true);
            }
        }

        @Override public void onReceivedHttpError(WebView view, WebResourceRequest request,
                                                  WebResourceResponse response) {
            // A missing static module prevents start() from ever running.
            // Gallery thumbnails, unlike the player module graph, are optional.
            if (request == null || request.getUrl() == null) return;
            String path = request.getUrl().getPath();
            if (request.isForMainFrame() || (path != null && path.endsWith(".mjs")
                    && !path.endsWith("/club/openings.mjs"))) {
                String current = history == null ? null : history.current();
                unavailable(liveFallbackUrl(current, request.getUrl().toString()), true);
            }
        }

        @Override public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail detail) {
            String current = history == null ? null : history.current();
            destroyPlayer();
            unavailable(liveFallbackUrl(current, null), false);
            return true;
        }
    }

    @Override protected void onPause() {
        resumed = false;
        closePermissionReader();
        permissions.detach();
        if (audio != null) audio.pause();
        if (gamepad != null) gamepad.resetMotionCache();
        if (player != null) player.onPause();
        super.onPause();
    }

    @Override public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        if (viewer != null) viewer.focusChanged(focused);
    }

    @Override protected void onResume() {
        super.onResume();
        resumed = true;
        if (audio != null) audio.resume();
        NativeAppearance.apply(this);
        if (player != null) {
            player.onResume();
            NativeAppearance.offline(player);
            if (viewer != null) viewer.resume();
        }
    }

    private void destroyPlayer() {
        closePermissionReader();
        permissions.navigate(null);
        cancelExit();
        files.destroy();
        if (downloads != null) downloads.destroy();
        if (audioBridge != null) audioBridge.detach();
        if (gamepad != null) gamepad.setWebView(null);
        if (player == null) return;
        if (viewer != null) viewer.exit();
        if (player.getParent() instanceof ViewGroup) ((ViewGroup) player.getParent()).removeView(player);
        player.destroy();
        player = null;
    }

    @Override protected void onDestroy() {
        if (errorDialog != null) {
            try {
                errorDialog.dismiss();
            } catch (IllegalArgumentException detached) {
                // Window already detached during teardown.
            }
            errorDialog = null;
        }
        errorDialogShowing = false;
        ViewerControls.unregisterBackCallback(this, backCallback);
        backCallback = null;
        destroyPlayer();
        if (audio != null) audio.release();
        super.onDestroy();
    }
}
