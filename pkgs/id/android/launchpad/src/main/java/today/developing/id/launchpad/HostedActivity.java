package today.developing.id.launchpad;

import android.annotation.SuppressLint;
import android.app.Activity;
import android.app.AlertDialog;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Process;
import android.provider.DocumentsContract;
import android.view.Gravity;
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
import android.window.OnBackInvokedDispatcher;

import java.io.ByteArrayInputStream;
import java.net.URI;
import java.util.Collections;
import java.util.List;

/** Online first-party pages share WebView cookies and DOM storage. Browser credentials stay in the browser. */
public final class HostedActivity extends Activity {
    private static final String PAGE = "hostedPage";
    private static final int PICK = 81;
    private WebView web;
    private ProgressBar loading;
    private ValueCallback<Uri[]> pending;
    private boolean picking, multiple;
    private String current;
    private AccountBadge badge;
    private ViewerControls viewer;
    private GoogleSignIn signIn;
    static final String ACCOUNT = Catalog.STORE + "?account=1";

    static void google(Context context) {
        start(context, new Intent(context, HostedActivity.class)
                .putExtra(PAGE, ACCOUNT).putExtra("google", true));
    }

    public static boolean open(Context context, String url) {
        if (!HostedLinks.page(url) || HostedLinks.handoff(url)) return false;
        Intent intent = new Intent(context, HostedActivity.class).putExtra(PAGE, url);
        return start(context, intent);
    }

    /** Use the default browser's non-ephemeral Custom Tab. No cookie or token is attached to this intent. */
    public static boolean signed(Context context, String url) {
        if (!HostedLinks.page(url)) return false;
        Bundle extras = new Bundle();
        extras.putBinder("android.support.customtabs.extra.SESSION", null);
        Intent tab = new Intent(Intent.ACTION_VIEW, Uri.parse(url)).addCategory(Intent.CATEGORY_BROWSABLE);
        tab.putExtras(extras);
        return start(context, tab);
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
        if (!HostedLinks.page(current) || HostedLinks.handoff(current)) {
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
        badge = new AccountBadge(this, account, null);
        ViewerControls.action(bar, "Full", 1, () -> viewer.expand()).setContentDescription("Full screen");
        ViewerControls.action(bar, "More", 1, this::more);
        ViewerControls.action(bar, "Close", 1, this::finish);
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
        WebSettings settings = web.getSettings();
        settings.setAllowContentAccess(false);
        settings.setAllowFileAccess(false);
        settings.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
        settings.setSupportMultipleWindows(false);
        settings.setJavaScriptCanOpenWindowsAutomatically(false);
        settings.setDomStorageEnabled(true);
        settings.setJavaScriptEnabled(true);
        settings.setUserAgentString(settings.getUserAgentString() + " IDLaunchpadAndroid/1.0 IDMultiPick/1 IDGoogle/1");
        CookieManager.getInstance().setAcceptThirdPartyCookies(web, false);
        web.setWebViewClient(new LocalPages());
        web.setWebChromeClient(new Chrome());
        web.setDownloadListener((url, agent, disposition, type, length) -> browser());
        if (Build.VERSION.SDK_INT >= 33) {
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                    OnBackInvokedDispatcher.PRIORITY_DEFAULT, this::back);
        }
        signIn = new GoogleSignIn(this, () -> {
            if (web != null) web.loadUrl(ACCOUNT + "&connected=1");
        }, () -> {
            if (web != null) web.loadUrl(ACCOUNT + "&pair=1");
        });
        web.loadUrl(current);
        if (HostedLinks.player(current)) viewer.openPlayer();
        if (state == null && ACCOUNT.equals(current) && getIntent().getBooleanExtra("google", false)) {
            signIn.start();
        }
    }

    private void account() {
        if (web == null) return;
        if (ACCOUNT.equals(getIntent().getStringExtra(PAGE))) web.loadUrl(ACCOUNT);
        else open(this, ACCOUNT);
    }

    private void more() {
        new AlertDialog.Builder(this).setTitle(badge.description())
                .setItems(new String[]{"Share a public link", "Open in browser", "View settings"},
                        (dialog, which) -> {
                            if (which == 0) share();
                            else if (which == 1) browser();
                            else viewer.settings();
                        })
                .setNegativeButton("Cancel", null).show();
    }

    private void unavailable() {
        new AlertDialog.Builder(this).setTitle("Online player unavailable")
                .setMessage("Update Android System WebView or open this page in your browser.")
                .setPositiveButton("Browser", (dialog, which) -> signed(this, current))
                .setNegativeButton("Close", null).setOnDismissListener(dialog -> finish()).show();
    }

    private void back() {
        if (viewer != null && viewer.exit()) return;
        if (web != null && web.canGoBack()) web.goBack();
        else finish();
    }

    @Override public void onBackPressed() { back(); }

    private void share() {
        String link = HostedLinks.share(current);
        if (link == null) return;
        Intent share = new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, link);
        start(this, Intent.createChooser(share, "Share a public link"));
    }

    private void browser() {
        String page = current;
        new AlertDialog.Builder(this).setTitle("Open in your browser?")
                .setMessage(badge.description() + "\n\nYour browser has a separate sign-in. "
                        + "Local files and edits stay in this app. Choose App account to sign in or switch IDs here.")
                .setPositiveButton("Open page", (d, w) -> signed(this, page))
                .setNeutralButton("App account", (d, w) -> account())
                .setNegativeButton("Cancel", null).show();
    }

    private void external(URI uri) {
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
            if ((Catalog.STORE + "?native-google=1").equals(url)) {
                if (HostedLinks.google(view.getUrl(), url, tap)) signIn.start();
                return true;
            }
            if (HostedLinks.handoff(url)) {
                if (tap) signed(HostedActivity.this, url);
                return true;
            }
            if (HostedLinks.page(url)) return false;
            if (tap) {
                URI uri = HostedLinks.https(url);
                if (uri != null && !Catalog.ORIGIN.equals("https://" + uri.getRawAuthority())) external(uri);
                else if (url.endsWith(".download") || url.startsWith("blob:")) browser();
            }
            return true;
        }

        @Override public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
            String url = request.getUrl().toString();
            // Only the public host serves code, APIs and frames. Never render
            // Google authentication or an Android handoff inside the WebView.
            if (!HostedLinks.handoff(url) && (request.isForMainFrame()
                    ? HostedLinks.page(url) : HostedLinks.resource(url))) return null;
            return new WebResourceResponse("text/plain", "UTF-8", 403, "Blocked",
                    Collections.emptyMap(), new ByteArrayInputStream(new byte[0]));
        }

        @Override public void onPageFinished(WebView view, String url) {
            if (web == view) badge.refresh();
        }

        @Override public void onPageStarted(WebView view, String url, Bitmap icon) {
            completePick(null);
            if (!HostedLinks.player(url)) viewer.exit();
            if (HostedLinks.page(url) && !HostedLinks.handoff(url)) current = url;
        }

        @Override public void doUpdateVisitedHistory(WebView view, String url, boolean reload) {
            if (HostedLinks.page(url) && !HostedLinks.handoff(url)) current = url;
        }

        @Override public void onReceivedError(WebView view, WebResourceRequest request, WebResourceError error) {
            if (!request.isForMainFrame() || isFinishing()) return;
            new AlertDialog.Builder(HostedActivity.this).setTitle("Could not open this page")
                    .setMessage("Check your connection, or return to the catalog and choose Launch on an installed app.")
                    .setPositiveButton("Retry", (d, w) -> view.loadUrl(current))
                    .setNegativeButton("Back", (d, w) -> back()).show();
        }

        @Override public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail detail) {
            destroyView();
            unavailable();
            return true;
        }
    }

    private final class Chrome extends WebChromeClient {
        @Override public void onShowCustomView(View view, CustomViewCallback callback) {
            viewer.showCustom(view, callback);
        }

        @Override public void onHideCustomView() { viewer.hideCustom(); }

        @Override public void onProgressChanged(WebView view, int progress) {
            loading.setProgress(progress);
            loading.setVisibility(progress >= 100 ? View.GONE : View.VISIBLE);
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
            Intent pick = new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("*/*")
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
        return "content".equals(uri.getScheme()) && uri.getAuthority() != null
                && !uri.getAuthority().equals(getPackageName()) && DocumentsContract.isDocumentUri(this, uri)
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
        super.onSaveInstanceState(state);
    }

    @Override protected void onPause() {
        if (badge != null) badge.pause();
        if (web != null) {
            web.onPause();
            CookieManager.getInstance().flush();
        }
        super.onPause();
    }

    @Override protected void onResume() {
        super.onResume();
        if (web != null) {
            web.onResume();
            badge.resume();
            viewer.resume();
        }
    }

    private void destroyView() {
        completePick(null);
        if (web == null) return;
        viewer.exit();
        if (web.getParent() instanceof ViewGroup) ((ViewGroup) web.getParent()).removeView(web);
        web.destroy();
        web = null;
    }

    @Override protected void onDestroy() {
        if (badge != null) badge.close();
        if (signIn != null) signIn.close();
        destroyView();
        super.onDestroy();
    }
}
