package today.developing.id.launchpad;

import android.annotation.SuppressLint;
import android.app.Activity;
import android.app.AlertDialog;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.Process;
import android.provider.DocumentsContract;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.webkit.CookieManager;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.Toast;

import java.io.ByteArrayInputStream;
import java.net.URI;
import java.util.ArrayList;
import java.util.Collections;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.RejectedExecutionException;

/** Online first-party pages share WebView cookies, automatic Cloudflare sync, and local offline cache. */
public final class HostedActivity extends Activity {
    private static final String FULLSCREEN = "fullscreen";
    private static final String PAGE = "hostedPage";
    private static final String PENDING_HANDOFF = "pendingHandoffUrl";
    private static final int PICK = 81;
    private WebView web;
    private ProgressBar loading;
    private ValueCallback<Uri[]> pending;
    private boolean picking, multiple;
    private volatile String current; // Also read by shouldInterceptRequest on the WebView IO thread.
    private String pendingHandoffUrl;
    private String lastHandledHandoffReturn;
    private AlertDialog leaveDialog;
    private AlertDialog handoffDialog;
    private AlertDialog approveLinkDialog;
    private Runnable approveEnableTask;
    private Runnable superBackTimeout;
    private final SuperBack superBack = new SuperBack();
    private final Handler mainHandler = new Handler(Looper.getMainLooper());
    private final ExecutorService linkIo = Executors.newSingleThreadExecutor();
    private AccountBadge badge;
    private ViewerControls viewer;
    private GoogleSignIn signIn;
    private LaunchpadAudio audio;
    private AudioBridge audioBridge;
    private IrohRemoteBridge irohBridge;
    private GamepadBridge gamepad;
    private AppDownloads downloads;
    private Object backCallback;
    static final String ACCOUNT = Catalog.STORE + "?account=1";

    static void openAccount(Context context, boolean returning) {
        start(context, new Intent(context, HostedActivity.class)
                .putExtra(PAGE, ACCOUNT).putExtra("returning", returning));
    }

    public static boolean open(Context context, String url) {
        if (context == null || !HostedLinks.page(url) || HostedLinks.handoff(url)
                || HostedLinks.hasApproveLinkParam(url)) return false;
        String local = MachineAssets.fromHosted(url);
        if (local != null) {
            return start(context, new Intent(context, CartridgeActivity.class)
                    .putExtra(CartridgeActivity.PAGE, local));
        }
        Intent intent = new Intent(context, HostedActivity.class).putExtra(PAGE, url);
        return start(context, intent);
    }

    static boolean externalBrowser(Context context, String url) {
        if (context == null) return false;
        String link = HostedLinks.share(url);
        return link != null && launchBrowser(context, link);
    }

    // Resolving our verified URL directly would send the user right back to Launchpad.
    // Query a generic HTTPS destination locally and use only explicit browser packages.
    private static boolean launchBrowser(Context context, String url) {
        PackageManager manager = context.getPackageManager();
        Intent probe = new Intent(Intent.ACTION_VIEW, Uri.parse("https://example.invalid/"))
                .addCategory(Intent.CATEGORY_BROWSABLE);
        ResolveInfo preferred = manager.resolveActivity(probe, PackageManager.MATCH_DEFAULT_ONLY);
        String browser = preferred == null || preferred.activityInfo == null
                ? null : preferred.activityInfo.packageName;
        LinkedHashSet<String> candidates = new LinkedHashSet<>();
        for (ResolveInfo info : manager.queryIntentActivities(probe, PackageManager.MATCH_DEFAULT_ONLY)) {
            if (info.activityInfo != null && info.activityInfo.exported) {
                String name = info.activityInfo.packageName;
                if (!context.getPackageName().equals(name) && !"android".equals(name)) candidates.add(name);
            }
        }
        if (candidates.isEmpty()) {
            Toast.makeText(context, "Install or enable a web browser to open this page.", Toast.LENGTH_LONG).show();
            return false;
        }
        Intent view = new Intent(Intent.ACTION_VIEW, Uri.parse(url)).addCategory(Intent.CATEGORY_BROWSABLE);
        if (candidates.contains(browser)) return start(context, view.setPackage(browser));
        List<Intent> targets = new ArrayList<>();
        for (String name : candidates) targets.add(new Intent(view).setPackage(name));
        Intent first = targets.remove(0);
        if (targets.isEmpty()) return start(context, first);
        Intent chooser = Intent.createChooser(first, "Open in browser");
        chooser.putExtra(Intent.EXTRA_INITIAL_INTENTS, targets.toArray(new Intent[0]));
        return start(context, chooser);
    }

    private static boolean start(Context context, Intent intent) {
        if (!(context instanceof Activity)) intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        try {
            context.startActivity(intent);
            return true;
        } catch (ActivityNotFoundException | SecurityException unavailable) {
            Toast.makeText(context, "No app could open this link.", Toast.LENGTH_SHORT).show();
            return false;
        }
    }

    @Override @SuppressLint("SetJavaScriptEnabled")
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        current = state == null ? getIntent().getStringExtra(PAGE) : state.getString(PAGE);
        pendingHandoffUrl = state == null ? null : HostedLinks.safeHandoffRetryUrl(state.getString(PENDING_HANDOFF));
        if (!HostedLinks.page(current) || HostedLinks.handoff(current)
                || HostedLinks.hasApproveLinkParam(current)) {
            finish();
            return;
        }
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(Color.rgb(16, 25, 34));
        LinearLayout bar = new LinearLayout(this);
        bar.setGravity(Gravity.CENTER_VERTICAL);
        ViewerControls.action(bar, "Back", 1, this::back);
        Button account = ViewerControls.action(bar, "Sign in", 1.75f, this::account);
        account.setTextColor(0xff70e1c2);
        badge = new AccountBadge(this, account);
        ViewerControls.action(bar, "Full", 1, () -> viewer.expand()).setContentDescription("Full screen");
        ViewerControls.action(bar, "More", 1, this::more);
        root.addView(bar, new LinearLayout.LayoutParams(-1, -2));
        loading = new ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal);
        root.addView(loading, new LinearLayout.LayoutParams(-1, -2));
        setContentView(root);
        Edges.apply(root);
        try {
            web = new WebView(this);
        } catch (RuntimeException missingWebView) {
            unavailable();
            return;
        }
        root.addView(web, new LinearLayout.LayoutParams(-1, 0, 1));
        viewer = new ViewerControls(this, root, bar, web);
        audio = new LaunchpadAudio(this);
        audioBridge = new AudioBridge(this, audio);
        irohBridge = new IrohRemoteBridge(this);
        gamepad = new GamepadBridge(web);
        downloads = new AppDownloads(this, false);
        WebSettings settings = web.getSettings();
        settings.setAllowContentAccess(false);
        settings.setAllowFileAccess(false);
        settings.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
        settings.setSupportMultipleWindows(false);
        settings.setJavaScriptCanOpenWindowsAutomatically(false);
        settings.setDomStorageEnabled(true);
        settings.setJavaScriptEnabled(true);
        settings.setMediaPlaybackRequiresUserGesture(false);
        settings.setUserAgentString(settings.getUserAgentString() + " IDLaunchpadAndroid/1.0 IDMultiPick/1 IDGoogle/1 IDBuild/"
                + BuildConfig.VERSION_CODE);
        CookieManager.getInstance().setAcceptThirdPartyCookies(web, false);
        web.setWebViewClient(new LocalPages());
        web.setWebChromeClient(new Chrome());
        web.setDownloadListener((url, agent, disposition, type, length) -> {
            if (downloads != null) downloads.startHttp(url, agent, disposition, type, length);
        });
        backCallback = ViewerControls.registerBackCallback(this, this::back);
        signIn = new GoogleSignIn(this, () -> {
            if (web != null) leavePage(() -> web.loadUrl(ACCOUNT + "&connected=1"));
        }, () -> {
            if (web != null) leavePage(() -> web.loadUrl(ACCOUNT + "&pair=1"));
        });
        boolean handledHandoffError = false;
        if (state == null) {
            Uri returnUri = getIntent().getData();
            if (returnUri != null) {
                handledHandoffError = handleHandoffReturn(returnUri);
            }
            if (!handledHandoffError) {
                handledHandoffError = handleHandoffReturn(current);
                if (handledHandoffError) {
                    current = ACCOUNT;
                }
            }
        }
        viewer.restoreInitial(state != null && state.containsKey(FULLSCREEN)
                ? state.getBoolean(FULLSCREEN) : null);
        web.loadUrl(current);
        if (state == null && !handledHandoffError && ACCOUNT.equals(current)
                && getIntent().getBooleanExtra("returning", false)) {
            signIn.offerReturning();
        }
    }

    private void account() {
        if (web == null) return;
        leavePage(() -> {
            if (web == null) return;
            if (badge != null && badge.isSignedIn()) {
                web.loadUrl(HostedLinks.PROFILE);
            } else if (badge != null && (!AccountBadge.isSettled(badge.current())
                    || (badge.current() != null && badge.current().isUnverified()))) {
                if (AccountBadge.wasSignedInForCookie(safeSessionCookie())) {
                    web.loadUrl(HostedLinks.PROFILE);
                } else {
                    Toast.makeText(this, "Checking your account…", Toast.LENGTH_SHORT).show();
                    badge.refresh();
                }
            } else if (ACCOUNT.equals(getIntent().getStringExtra(PAGE))) {
                web.loadUrl(ACCOUNT);
            } else if (badge != null) {
                badge.openAccount();
            }
        });
    }

    static String resolveAppPageUrl(String webUrl, String fallbackUrl) {
        String candidate = webUrl != null ? webUrl : fallbackUrl;
        String appId = CatalogRouting.extractPlayerAppId(candidate);
        if (appId == null) appId = CatalogRouting.extractListingId(candidate);
        if (appId == null && CatalogRouting.isSuperUrl(candidate)) appId = CatalogRouting.SUPER_ID;
        if (appId == null && fallbackUrl != null) {
            appId = CatalogRouting.extractPlayerAppId(fallbackUrl);
            if (appId == null) appId = CatalogRouting.extractListingId(fallbackUrl);
            if (appId == null && CatalogRouting.isSuperUrl(fallbackUrl)) appId = CatalogRouting.SUPER_ID;
        }
        return appId != null ? Catalog.listingUrl(appId) : Catalog.STORE;
    }

    private String currentAppPageUrl() {
        return resolveAppPageUrl(web != null ? web.getUrl() : null, current);
    }

    void prepareSystemPrompt() {
        if (viewer != null) viewer.exitForSystemPrompt();
    }

    private void more() {
        if (isFinishing() || isDestroyed() || badge == null) return;
        AlertDialog menu = new AlertDialog.Builder(this).setTitle(badge.description())
                .setItems(new String[]{"App page", "Share a public link", "My profile", "Pages", "Appearance",
                        "Sound & music", "View settings", "Sign-in help", "Open in browser", "Close page"},
                        (dialog, which) -> {
                    switch (which) {
                        case 0: if (web != null) leavePage(() -> web.loadUrl(currentAppPageUrl())); break;
                        case 1: share(); break;
                        case 2: if (web != null) leavePage(() -> web.loadUrl(HostedLinks.PROFILE)); break;
                        case 3: if (web != null) leavePage(() -> web.loadUrl(HostedLinks.PAGES)); break;
                        case 4: if (web != null) leavePage(() -> web.loadUrl(HostedLinks.APPEARANCE)); break;
                        case 5: if (viewer != null) viewer.audioSettings(audioBridge, audio); break;
                        case 6: if (viewer != null) viewer.settings(); break;
                        case 7: signInHelp(); break;
                        case 8: browser(); break;
                        case 9: leavePage(this::finish); break;
                    }
                }).setNegativeButton("Cancel", null).create();
        menu.show();
    }

    private void signInHelp() {
        if (isFinishing() || isDestroyed() || badge == null) return;
        new AlertDialog.Builder(this).setTitle("Your app account")
                .setMessage(badge.description() + "\n\nOnline pages in Launchpad use this app’s sign-in and sync automatically to Cloudflare. "
                        + "Open your account to manage linked IDs, use Google, or pair across devices.\n\n"
                        + "Offline play caches data on this device. Your external browser only keeps its own sign-in if you open a link there.")
                .setPositiveButton(badge.isSignedIn() ? "Open profile" : "Open account", (d, w) -> account())
                .setNegativeButton("Cancel", null).show();
    }

    private boolean handleHandoffReturn(Uri returnUri) {
        String raw = returnUri == null ? null : returnUri.toString();
        HostedLinks.HandoffNotice notice = HostedLinks.classifyHandoffReturn(returnUri, pendingHandoffUrl);
        return applyHandoffNotice(notice, raw);
    }

    private boolean handleHandoffReturn(String returnUrl) {
        HostedLinks.HandoffNotice notice = HostedLinks.classifyHandoffReturnString(returnUrl, pendingHandoffUrl);
        return applyHandoffNotice(notice, returnUrl);
    }

    private boolean applyHandoffNotice(HostedLinks.HandoffNotice notice, String returnUrl) {
        if (notice == null || notice.outcome == HostedLinks.HandoffOutcome.NONE) return false;
        // Clear stale handoff state on every terminal outcome so nothing auto-retries.
        pendingHandoffUrl = null;
        if (notice.outcome == HostedLinks.HandoffOutcome.SUCCESS) {
            lastHandledHandoffReturn = null;
            return false;
        }
        lastHandledHandoffReturn = returnUrl;
        showHandoffError(notice);
        return true;
    }

    private void showHandoffError(HostedLinks.HandoffNotice notice) {
        if (isFinishing() || isDestroyed() || notice == null) return;
        dismissHandoffDialog();
        String title;
        switch (notice.outcome) {
            case EXPIRED: title = "Approval expired"; break;
            case CANCELLED: title = "Approval cancelled"; break;
            default: title = "Approval failed"; break;
        }
        AlertDialog.Builder builder = new AlertDialog.Builder(this)
                .setTitle(title)
                .setMessage(notice.message)
                .setOnCancelListener(d -> returnToAccountCleanly())
                .setOnDismissListener(d -> {
                    if (d == handoffDialog) handoffDialog = null;
                });
        if (notice.canRetry && notice.retryUrl != null) {
            final String retryTarget = notice.retryUrl;
            builder.setNegativeButton("Account", (d, w) -> returnToAccountCleanly());
            builder.setPositiveButton("Retry", (d, w) -> {
                pendingHandoffUrl = null;
                lastHandledHandoffReturn = null;
                if (isFinishing() || isDestroyed()) return;
                // Explicit button tap is a fresh user gesture; validate before opening.
                if (HostedLinks.handoff(retryTarget)) {
                    pendingHandoffUrl = retryTarget;
                    if (!launchBrowser(HostedActivity.this, retryTarget)) {
                        pendingHandoffUrl = null;
                    }
                } else if (HostedLinks.page(retryTarget) && web != null) {
                    web.loadUrl(retryTarget);
                } else {
                    returnToAccountCleanly();
                }
            });
        } else {
            builder.setPositiveButton("Account", (d, w) -> returnToAccountCleanly());
        }
        handoffDialog = builder.show();
    }

    private void returnToAccountCleanly() {
        pendingHandoffUrl = null;
        lastHandledHandoffReturn = null;
        if (web != null && !isFinishing() && !isDestroyed()) {
            web.loadUrl(ACCOUNT);
        }
    }

    private void dismissHandoffDialog() {
        if (handoffDialog != null) {
            if (handoffDialog.isShowing()) {
                try {
                    handoffDialog.dismiss();
                } catch (IllegalArgumentException detached) {
                    // Window already detached during teardown.
                }
            }
            handoffDialog = null;
        }
    }

    private void unavailable() {
        if (isFinishing() || isDestroyed()) return;
        new AlertDialog.Builder(this).setTitle("Online player unavailable")
                .setMessage("Update Android System WebView or open this page in your browser.")
                .setPositiveButton("Browser", (dialog, which) -> browser())
                .setNegativeButton("Close", null).setOnDismissListener(dialog -> finish()).show();
    }

    private void back() {
        if (viewer != null && viewer.exit()) return;
        final WebView view = web;
        if (view != null && !isFinishing() && !isDestroyed() && SuperBack.isSuperPage(view.getUrl())) {
            cancelSuperBack();
            final long token = superBack.nextGeneration();
            final Runnable fallback = () -> {
                if (isFinishing() || isDestroyed() || !superBack.complete(token)) return;
                superBackTimeout = null;
                leavePage(() -> {
                    if (web != null && web.canGoBack()) web.goBack();
                    else finish();
                });
            };
            superBackTimeout = fallback;
            view.postDelayed(fallback, SuperBack.TIMEOUT_MS);
            try {
                view.evaluateJavascript(SuperBack.CHECK_SCRIPT, result -> {
                    if (isFinishing() || isDestroyed() || !superBack.complete(token)) return;
                    if (web != null && superBackTimeout != null) web.removeCallbacks(superBackTimeout);
                    superBackTimeout = null;
                    if (SuperBack.handled(result)) return;
                    leavePage(() -> {
                        if (web != null && web.canGoBack()) web.goBack();
                        else finish();
                    });
                });
            } catch (RuntimeException unavailable) {
                view.removeCallbacks(fallback);
                fallback.run();
            }
            return;
        }
        leavePage(() -> {
            if (web != null && web.canGoBack()) web.goBack();
            else finish();
        });
    }

    private void cancelSuperBack() {
        superBack.cancel();
        if (web != null && superBackTimeout != null) {
            web.removeCallbacks(superBackTimeout);
        }
        superBackTimeout = null;
    }

    private final PageExit pageExit = new PageExit(new PageExit.Host() {
        @Override public void evaluate(String script, java.util.function.Consumer<String> result) {
            if (web != null && !isDestroyed() && !isFinishing()) web.evaluateJavascript(script, result::accept);
            else result.accept(null);
        }

        @Override public void later(int delayMillis, Runnable task) {
            if (web != null && !isDestroyed() && !isFinishing()) web.postDelayed(task, delayMillis);
        }

        @Override public void confirm(Runnable leave, Runnable stay) {
            if (isDestroyed() || isFinishing()) {
                stay.run();
                return;
            }
            leaveDialog = new AlertDialog.Builder(HostedActivity.this)
                    .setTitle("Leave this page?")
                    .setMessage("Some edits may not be saved. Stay to retry or copy your changes.")
                    .setNegativeButton("Stay", (d, w) -> stay.run())
                    .setPositiveButton("Leave anyway", (d, w) -> leave.run())
                    .setOnCancelListener(d -> stay.run())
                    .show();
        }
    });

    private void leavePage(Runnable action) {
        if (web != null && HostedLinks.pages(current)) pageExit.leave(action);
        else action.run();
    }

    private void cancelExit() {
        pageExit.cancel();
        if (leaveDialog != null) {
            if (leaveDialog.isShowing()) leaveDialog.dismiss();
            leaveDialog = null;
        }
    }

    @Override public boolean dispatchKeyEvent(KeyEvent event) {
        if (gamepad != null && web != null && gamepad.handleKeyEvent(event)) return true;
        return super.dispatchKeyEvent(event);
    }

    @Override public boolean dispatchGenericMotionEvent(MotionEvent event) {
        if (gamepad != null && web != null && gamepad.handleMotionEvent(event)) return true;
        return super.dispatchGenericMotionEvent(event);
    }

    // Fallback for API 26-32 (API 33+ dispatches via OnBackInvokedCallback with manifest opt-in).
    // androidx.activity is not a dependency, so API 33+ uses OnBackInvokedCallback directly.
    @SuppressWarnings("deprecation")
    @Override public void onBackPressed() { back(); }

    private void share() {
        String link = HostedLinks.share(current);
        if (link == null) return;
        Intent share = new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, link);
        start(this, Intent.createChooser(share, "Share a public link"));
    }

    private void browser() {
        if (externalBrowser(this, current)) {
            Toast.makeText(this, "Opened externally. Downloads stay inside Launchpad.", Toast.LENGTH_SHORT).show();
        }
    }

    private void showHandoffChoiceDialog(String handoffUrl) {
        if (isFinishing() || isDestroyed() || !HostedLinks.handoff(handoffUrl)) return;
        dismissApproveLinkDialog();
        String ticket = HostedLinks.handoffTicket(handoffUrl);
        approveLinkDialog = new AlertDialog.Builder(this)
                .setTitle("Approve this link?")
                .setMessage("If you clicked Link on this device, approve it directly here. "
                        + "If you are linking from another device, use the 6-digit code in your browser.")
                .setPositiveButton("Yes, approve link", (d, w) -> approveSameDevice(ticket, handoffUrl))
                .setNeutralButton("Use 6-digit code in browser", (d, w) -> startExternalHandoff(handoffUrl))
                .setNegativeButton("Cancel", null)
                .setOnDismissListener(d -> {
                    if (d == approveLinkDialog) approveLinkDialog = null;
                })
                .show();
    }

    private void startExternalHandoff(String url) {
        if (isFinishing() || isDestroyed() || !HostedLinks.handoff(url)) return;
        pendingHandoffUrl = url;
        lastHandledHandoffReturn = null;
        if (!launchBrowser(HostedActivity.this, url)) {
            pendingHandoffUrl = null;
        }
    }

    private static String safeSessionCookie() {
        try {
            String value = GoogleSignIn.session();
            return value == null ? "" : value;
        } catch (RuntimeException missingWebView) {
            return "";
        }
    }

    private void approveSameDevice(String ticket, String fallbackBrowserUrl) {
        if (isFinishing() || isDestroyed() || !SameDeviceLink.isValidTicket(ticket)) return;
        String cookieHeader = AppSession.cookieHeader(safeSessionCookie());
        if (cookieHeader == null || cookieHeader.isEmpty()) {
            showSameDeviceFallbackDialog("Sign in to Launchpad before approving this link.", fallbackBrowserUrl);
            return;
        }
        String previewPayload = SameDeviceLink.buildPreviewRequest(ticket);
        try {
            linkIo.execute(() -> {
                SameDeviceLink.HttpResult res = SameDeviceLink.postAuth(previewPayload, cookieHeader);
                runOnUiThread(() -> {
                    if (isFinishing() || isDestroyed()) return;
                    SameDeviceLink.Preview preview = res.status == 200
                            ? SameDeviceLink.parsePreviewResponse(res.body, System.currentTimeMillis())
                            : null;
                    if (preview != null) {
                        showSameDeviceConfirmDialog(ticket, preview, cookieHeader, fallbackBrowserUrl);
                    } else if (res.isStepUpRequired()) {
                        showStepUpRequiredDialog(res.errorMessage);
                    } else if (SameDeviceLink.isCrossMachineOrFallbackStatus(res.status) || res.status == 200) {
                        showSameDeviceFallbackDialog(
                                "This link isn’t available for same-device approval. "
                                        + "Use the 6-digit code flow if you are linking across devices.",
                                fallbackBrowserUrl);
                    } else {
                        showSameDeviceFallbackDialog(
                                res.error != null ? res.error : "Could not check this link right now.",
                                fallbackBrowserUrl);
                    }
                });
            });
        } catch (RejectedExecutionException shuttingDown) {
            // Activity shutting down.
        }
    }

    private void showSameDeviceConfirmDialog(String ticket, SameDeviceLink.Preview preview,
                                             String cookieHeader, String fallbackBrowserUrl) {
        if (isFinishing() || isDestroyed()) return;
        dismissApproveLinkDialog();
        AlertDialog dialog = new AlertDialog.Builder(this)
                .setTitle("Approve this link?")
                .setMessage(preview.formatMessage())
                .setPositiveButton("Yes, approve link", (d, w) ->
                        submitSameDeviceApproval(ticket, preview, cookieHeader, fallbackBrowserUrl))
                .setNegativeButton("Cancel", null)
                .setOnDismissListener(d -> {
                    cancelApproveEnable();
                    if (d == approveLinkDialog) approveLinkDialog = null;
                })
                .create();
        approveLinkDialog = dialog;
        dialog.show();
        final Button yes = dialog.getButton(AlertDialog.BUTTON_POSITIVE);
        if (yes != null) {
            // Guard against stray taps and overlay tapjacking before enabling approval.
            yes.setFilterTouchesWhenObscured(true);
            yes.setEnabled(false);
            Runnable enable = () -> {
                approveEnableTask = null;
                if (!isFinishing() && !isDestroyed() && approveLinkDialog == dialog && dialog.isShowing()) {
                    yes.setEnabled(true);
                }
            };
            approveEnableTask = enable;
            mainHandler.postDelayed(enable, SameDeviceLink.ENABLE_DELAY_MS);
        }
    }

    private void submitSameDeviceApproval(String ticket, SameDeviceLink.Preview preview,
                                          String cookieHeader, String fallbackBrowserUrl) {
        String liveCookie = AppSession.cookieHeader(safeSessionCookie());
        if (liveCookie == null || !liveCookie.equals(cookieHeader)) {
            showStepUpRequiredDialog("Your sign-in changed before approval completed. "
                    + "Verify your account and try linking again.");
            return;
        }
        if (System.currentTimeMillis() >= preview.expiresAt) {
            showSameDeviceFallbackDialog(
                    "This approval link expired. Request a new link or use the 6-digit code flow.",
                    fallbackBrowserUrl);
            return;
        }
        String payload = SameDeviceLink.buildApproveRequest(
                ticket, preview.targetId, preview.approvalNonce, null, null);
        try {
            linkIo.execute(() -> {
                SameDeviceLink.HttpResult res = SameDeviceLink.postAuth(payload, cookieHeader);
                runOnUiThread(() -> {
                    if (isFinishing() || isDestroyed()) return;
                    if (res.status == 200 && SameDeviceLink.isApproveSuccess(res.body)) {
                        if (badge != null) badge.refresh();
                        Toast.makeText(this, "Accounts linked.", Toast.LENGTH_SHORT).show();
                        if (web != null) {
                            leavePage(() -> {
                                if (web != null) web.loadUrl(HostedLinks.PROFILE);
                            });
                        }
                    } else if (res.isStepUpRequired()) {
                        showStepUpRequiredDialog(res.errorMessage);
                    } else if (SameDeviceLink.isCrossMachineOrFallbackStatus(res.status)) {
                        showSameDeviceFallbackDialog(
                                "Approval expired or requires cross-device verification. "
                                        + "Try the 6-digit code flow instead.",
                                fallbackBrowserUrl);
                    } else {
                        showSameDeviceFallbackDialog(
                                res.error != null ? res.error : "Could not approve this link right now.",
                                fallbackBrowserUrl);
                    }
                });
            });
        } catch (RejectedExecutionException shuttingDown) {
            // Activity shutting down.
        }
    }

    private void showStepUpRequiredDialog(String message) {
        if (isFinishing() || isDestroyed()) return;
        dismissApproveLinkDialog();
        String base = message != null && !message.trim().isEmpty()
                ? message.trim()
                : "Verify your account before approving this link.";
        String fullMessage = base
                + "\n\nOpening verification refreshes your session — then approve the link again from the requesting app or tab.";
        approveLinkDialog = new AlertDialog.Builder(this)
                .setTitle("Verify your account first")
                .setMessage(fullMessage)
                .setPositiveButton("Open verification", (d, w) -> {
                    if (!isFinishing() && !isDestroyed() && web != null) {
                        leavePage(() -> {
                            if (!isFinishing() && !isDestroyed() && web != null) web.loadUrl(ACCOUNT);
                        });
                    }
                })
                .setNegativeButton("Cancel", null)
                .setOnDismissListener(d -> {
                    if (d == approveLinkDialog) approveLinkDialog = null;
                })
                .show();
    }

    private void showSameDeviceFallbackDialog(String message, String fallbackBrowserUrl) {
        if (isFinishing() || isDestroyed()) return;
        dismissApproveLinkDialog();
        AlertDialog.Builder builder = new AlertDialog.Builder(this)
                .setTitle("Use 6-digit code?")
                .setMessage(message)
                .setOnDismissListener(d -> {
                    if (d == approveLinkDialog) approveLinkDialog = null;
                });
        if (fallbackBrowserUrl != null && HostedLinks.handoff(fallbackBrowserUrl)) {
            builder.setPositiveButton("Use 6-digit code in browser", (d, w) -> startExternalHandoff(fallbackBrowserUrl));
            builder.setNegativeButton("Cancel", null);
        } else {
            builder.setPositiveButton("OK", null);
        }
        approveLinkDialog = builder.show();
    }

    private void cancelApproveEnable() {
        if (approveEnableTask != null) {
            mainHandler.removeCallbacks(approveEnableTask);
            approveEnableTask = null;
        }
    }

    private void dismissApproveLinkDialog() {
        cancelApproveEnable();
        if (approveLinkDialog != null) {
            if (approveLinkDialog.isShowing()) {
                try { approveLinkDialog.dismiss(); } catch (IllegalArgumentException ignored) {}
            }
            approveLinkDialog = null;
        }
    }

    private void external(URI uri) {
        if (isFinishing() || isDestroyed()) return;
        new AlertDialog.Builder(this).setTitle("Leave Launchpad?")
                .setMessage("Open " + uri.getRawAuthority() + " in another app? This site has its own privacy policy.")
                .setPositiveButton("Continue", (d, w) -> start(this, new Intent(Intent.ACTION_VIEW,
                        Uri.parse(uri.toASCIIString())).addCategory(Intent.CATEGORY_BROWSABLE)))
                .setNegativeButton("Cancel", null).show();
    }

    private final class LocalPages extends WebViewClient {
        @Override public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
            String url = request.getUrl().toString();
            boolean tap = request.isForMainFrame() && request.hasGesture() && !request.isRedirect()
                    && "GET".equals(request.getMethod());
            if (url.startsWith("id:")) {
                String store = tap ? HostedLinks.compact(url) : null;
                if (store != null) leavePage(() -> view.loadUrl(store));
                return true;
            }
            if ((Catalog.STORE + "?native-google=1").equals(url)) {
                if (HostedLinks.google(view.getUrl(), url, tap)) signIn.start();
                return true;
            }
            String destination = HostedLinks.canonical(url);
            if ((HostedLinks.isSameOrigin(url) || destination != null)
                    && (HostedLinks.hasApproveLinkParam(url) || HostedLinks.hasApproveLinkParam(destination))) {
                if (tap && HostedLinks.isApproveSourcePage(view.getUrl())) {
                    String ticket = HostedLinks.sameDeviceApproveTicket(url);
                    if (ticket == null) ticket = HostedLinks.sameDeviceApproveTicket(destination);
                    if (ticket != null) {
                        approveSameDevice(ticket, null);
                    } else {
                        Toast.makeText(HostedActivity.this,
                                "This approval link is invalid or expired.", Toast.LENGTH_SHORT).show();
                    }
                } else if (request.isForMainFrame()) {
                    Toast.makeText(HostedActivity.this,
                            "Open approval links directly from your Launchpad account or profile.",
                            Toast.LENGTH_SHORT).show();
                }
                return true;
            }
            if (HostedLinks.handoff(url)) {
                // Only an explicit tap on the account page may approve or hand off a link ticket.
                if (tap && HostedLinks.accountPage(view.getUrl())) {
                    showHandoffChoiceDialog(url);
                }
                return true;
            }
            if (destination != null) {
                if (url.equals(destination) && (!request.isForMainFrame() || request.isRedirect()
                        || !HostedLinks.pages(current))) return false;
                // Only replay GETs in the top frame. An alias must never turn
                // into a sign-in action or a browser handoff after normalization.
                if (request.isForMainFrame() && "GET".equals(request.getMethod())
                        && !HostedLinks.handoff(destination)
                        && !HostedLinks.hasApproveLinkParam(destination)
                        && !(Catalog.STORE + "?native-google=1").equals(destination)) {
                    leavePage(() -> view.loadUrl(destination));
                }
                return true;
            }
            if (tap) {
                URI uri = HostedLinks.https(url);
                if (uri != null && !Catalog.ORIGIN.equals("https://" + uri.getRawAuthority())) {
                    external(uri);
                } else if (DownloadPolicy.isDownloadPath(url)) {
                    if (downloads != null) {
                        downloads.startHttp(url, view.getSettings().getUserAgentString(), null, null, -1L);
                    } else {
                        Toast.makeText(HostedActivity.this,
                                "Download could not start. Reload the page and try again.", Toast.LENGTH_SHORT).show();
                    }
                } else if (url.regionMatches(true, 0, "data:", 0, 5)) {
                    if (downloads != null) {
                        downloads.startHttp(url, view.getSettings().getUserAgentString(), null, null, -1L);
                    } else {
                        Toast.makeText(HostedActivity.this,
                                "Download could not start. Reload the page and try again.", Toast.LENGTH_SHORT).show();
                    }
                } else if (url.regionMatches(true, 0, "blob:", 0, 5)) {
                    if (downloads != null) {
                        downloads.triggerBlobUrl(view, url);
                    } else {
                        Toast.makeText(HostedActivity.this,
                                "Download could not start. Reload the page and try again.", Toast.LENGTH_SHORT).show();
                    }
                }
            }
            return true;
        }

        @Override public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
            String url = request.getUrl().toString();
            // Only the public host serves code, APIs and frames. Never render
            // Google authentication or an Android handoff inside the WebView.
            if (HostedLinks.embeddedImage(current, url, request.isForMainFrame())
                    || HostedLinks.irohRelayPing(current, url)) return null;
            if (!HostedLinks.handoff(url) && !HostedLinks.hasApproveLinkParam(url) && (request.isForMainFrame()
                    ? HostedLinks.page(url) : HostedLinks.resource(url))) return null;
            return new WebResourceResponse("text/plain", "UTF-8", 403, "Blocked",
                    Collections.emptyMap(), new ByteArrayInputStream(new byte[0]));
        }

        @Override public void onPageFinished(WebView view, String url) {
            if (web == view && HostedLinks.page(url) && !HostedLinks.handoff(url)
                    && !HostedLinks.hasApproveLinkParam(url)) {
                NativeAppearance.read(web);
                badge.refresh();
                if (viewer != null) viewer.syncLayoutToWeb();
                if (audioBridge != null) audioBridge.attach(web, url);
                if (irohBridge != null) irohBridge.attach(web, url);
                if (downloads != null) downloads.attach(web, url);
            }
        }

        @Override public void onPageStarted(WebView view, String url, Bitmap icon) {
            cancelExit();
            cancelSuperBack();
            dismissApproveLinkDialog();
            completePick(null);
            if (audioBridge != null) audioBridge.detach();
            if (irohBridge != null) irohBridge.detach();
            if (downloads != null) downloads.detach();
            if (gamepad != null) gamepad.resetMotionCache();
            if (HostedLinks.page(url) && !HostedLinks.handoff(url) && !HostedLinks.hasApproveLinkParam(url)) {
                if (viewer != null) viewer.navigated(current, url);
                current = url;
                if (!url.equals(lastHandledHandoffReturn)) {
                    handleHandoffReturn(url);
                }
            }
        }

        @Override public void doUpdateVisitedHistory(WebView view, String url, boolean reload) {
            if (HostedLinks.page(url) && !HostedLinks.handoff(url) && !HostedLinks.hasApproveLinkParam(url)) {
                current = url;
            }
        }

        @Override public void onReceivedError(WebView view, WebResourceRequest request, WebResourceError error) {
            if (!request.isForMainFrame() || isDestroyed() || isFinishing() || web == null) return;
            String offlineApp = null;
            try {
                if (HostedLinks.player(current)) {
                    java.util.Map<String, String> params = Catalog.parameters(URI.create(current));
                    String candidate = params == null ? null : params.get("app");
                    if (PlayerActivity.available(HostedActivity.this, candidate)) offlineApp = candidate;
                }
            } catch (Exception ignored) {}
            AlertDialog.Builder prompt = new AlertDialog.Builder(HostedActivity.this)
                    .setTitle("Could not open this page")
                    .setMessage("Check your connection, or return to the catalog and choose Launch on an installed app.")
                    .setPositiveButton("Retry", (d, w) -> {
                        if (web != null && !isDestroyed() && !isFinishing()) view.loadUrl(current);
                    })
                    .setNegativeButton("Back", (d, w) -> back());
            if (offlineApp != null) {
                final String appId = offlineApp;
                prompt.setNeutralButton("Open Offline", (d, w) -> {
                    PlayerActivity.open(HostedActivity.this, appId);
                    finish();
                });
            }
            prompt.show();
        }

        @Override public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail detail) {
            destroyView();
            unavailable();
            return true;
        }
    }

    private final class Chrome extends WebChromeClient {
        @Override public void onShowCustomView(View view, CustomViewCallback callback) {
            if (viewer != null) viewer.showCustom(view, callback);
        }

        @Override public void onHideCustomView() {
            if (viewer != null) viewer.hideCustom();
        }

        @Override public void onProgressChanged(WebView view, int progress) {
            loading.setProgress(progress);
            loading.setVisibility(progress >= 100 || (viewer != null && viewer.isFull()) ? View.GONE : View.VISIBLE);
        }

        @Override public boolean onShowFileChooser(WebView view, ValueCallback<Uri[]> callback, FileChooserParams params) {
            boolean many = params.getMode() == FileChooserParams.MODE_OPEN_MULTIPLE;
            if (picking || !HostedLinks.page(view.getUrl()) || (!many && params.getMode() != FileChooserParams.MODE_OPEN)) {
                callback.onReceiveValue(null);
                return true;
            }
            pending = callback;
            multiple = many;
            picking = true;
            Intent pick = new Intent(Intent.ACTION_OPEN_DOCUMENT)
                    .setType(DocumentSelection.mimeType(params.getAcceptTypes()))
                    .addCategory(Intent.CATEGORY_OPENABLE).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                    .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, many);
            try {
                startActivityForResult(pick, PICK);
            } catch (ActivityNotFoundException | SecurityException missing) {
                picking = false;
                completePick(null);
            }
            return true;
        }
    }

    @Override protected void onActivityResult(int code, int result, Intent data) {
        super.onActivityResult(code, result, data);
        if (downloads != null && downloads.result(code, result, data)) return;
        if (code != PICK || !picking) return;
        if (pending == null || result != RESULT_OK || data == null) {
            picking = false;
            completePick(null);
            return;
        }
        final ValueCallback<Uri[]> request = pending;
        final boolean many = multiple;
        // Checking a large selection may call the document provider hundreds
        // of times. Keep the toolbar responsive. A navigation cancels pending.
        new Thread(() -> {
            Uri[] docs = chosenDocuments(data, many);
            runOnUiThread(() -> {
                picking = false;
                if (pending != request) return;
                if (isDestroyed() || isFinishing()) {
                    completePick(null);
                    return;
                }
                if (docs == null) {
                    Toast.makeText(this, many ? "Choose up to 500 readable files." : "Choose a readable file.",
                            Toast.LENGTH_SHORT).show();
                }
                completePick(docs);
            });
        }, "Launchpad-document-grants").start();
    }

    private Uri[] chosenDocuments(Intent data, boolean many) {
        try {
            ClipData clip = data.getClipData();
            List<Uri> documents = DocumentSelection.collect(many, clip == null ? 1 : clip.getItemCount(),
                    i -> clip == null ? data.getData() : clip.getItemAt(i).getUri(), this::readable);
            return documents.isEmpty() ? null : documents.toArray(new Uri[0]);
        } catch (RuntimeException unavailable) {
            return null;
        }
    }

    private boolean readable(Uri uri) {
        return uri != null && "content".equals(uri.getScheme()) && uri.getAuthority() != null
                && !uri.getAuthority().equals(getPackageName()) && !uri.getAuthority().equals(getPackageName() + ".updates")
                && DocumentsContract.isDocumentUri(this, uri)
                && checkUriPermission(uri, Process.myPid(), Process.myUid(), Intent.FLAG_GRANT_READ_URI_PERMISSION)
                    == PackageManager.PERMISSION_GRANTED;
    }

    private void completePick(Uri[] values) {
        ValueCallback<Uri[]> callback = pending;
        pending = null;
        if (callback != null) callback.onReceiveValue(values);
    }

    @Override protected void onSaveInstanceState(Bundle state) {
        state.putString(PAGE, current);
        if (viewer != null) state.putBoolean(FULLSCREEN, viewer.isFull());
        String safeRetry = HostedLinks.safeHandoffRetryUrl(pendingHandoffUrl);
        if (safeRetry != null) state.putString(PENDING_HANDOFF, safeRetry);
        super.onSaveInstanceState(state);
    }

    @Override protected void onPause() {
        cancelExit();
        cancelSuperBack();
        dismissApproveLinkDialog();
        if (audio != null) audio.pause();
        if (gamepad != null) gamepad.resetMotionCache();
        if (badge != null) badge.pause();
        if (web != null) {
            NativeAppearance.read(web);
            web.onPause();
            CookieManager.getInstance().flush();
        }
        super.onPause();
    }

    @Override public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        if (viewer != null) viewer.focusChanged(focused);
    }

    @Override protected void onResume() {
        super.onResume();
        if (audio != null) audio.resume();
        NativeAppearance.apply(this);
        if (web != null) {
            web.onResume();
            if (badge != null) badge.resume();
            if (viewer != null) viewer.resume();
        }
    }

    private void destroyView() {
        cancelExit();
        cancelSuperBack();
        dismissHandoffDialog();
        dismissApproveLinkDialog();
        completePick(null);
        if (audioBridge != null) audioBridge.detach();
        if (irohBridge != null) irohBridge.detach();
        if (downloads != null) downloads.detach();
        if (gamepad != null) gamepad.setWebView(null);
        if (web == null) return;
        if (viewer != null) viewer.exit();
        if (web.getParent() instanceof ViewGroup) ((ViewGroup) web.getParent()).removeView(web);
        web.destroy();
        web = null;
    }

    @Override protected void onDestroy() {
        ViewerControls.unregisterBackCallback(this, backCallback);
        backCallback = null;
        cancelSuperBack();
        dismissApproveLinkDialog();
        linkIo.shutdownNow();
        if (downloads != null) downloads.destroy();
        if (audio != null) audio.release();
        if (badge != null) badge.close();
        if (signIn != null) signIn.close();
        destroyView();
        super.onDestroy();
    }
}
