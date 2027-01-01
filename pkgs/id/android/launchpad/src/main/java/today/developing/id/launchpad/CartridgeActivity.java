package today.developing.id.launchpad;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Toast;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.util.Collections;

/** The shared cartridge console and controllers, served exclusively from the APK. */
public final class CartridgeActivity extends Activity {
    static final String PAGE = "cartridgePage";
    private static final int PICK = 73;
    private WebView console;
    private ValueCallback<Uri[]> selection;

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        String page = getIntent().getStringExtra(PAGE);
        final MachineAssets assets;
        try {
            assets = new MachineAssets(getAssets().open("cartridge-assets.txt"));
        } catch (IOException unavailable) {
            Toast.makeText(this, "Cartridge assets are missing. Reinstall Launchpad.", Toast.LENGTH_LONG).show();
            finish();
            return;
        }
        if (assets.resolve(page, true) == null) {
            finish();
            return;
        }
        console = new WebView(this);
        console.setFitsSystemWindows(true);
        setContentView(console);
        WebSettings settings = console.getSettings();
        settings.setAllowContentAccess(false);
        settings.setAllowFileAccess(false);
        settings.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
        settings.setCacheMode(WebSettings.LOAD_NO_CACHE);
        settings.setDomStorageEnabled(true);
        settings.setJavaScriptEnabled(true);
        console.setWebViewClient(new WebViewClient() {
            @Override public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                if (!request.isForMainFrame() || !"GET".equals(request.getMethod())) return true;
                String url = request.getUrl().toString();
                if (url.equals(MachineAssets.ORIGIN + "/try/store/")
                        || url.equals(MachineAssets.ORIGIN + "/try/super/")) {
                    HostedActivity.open(CartridgeActivity.this, Catalog.ORIGIN + request.getUrl().getPath());
                    return true;
                }
                return assets.resolve(url, true) == null;
            }

            @Override public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
                String path = assets.resolve(request.getUrl().toString(), request.isForMainFrame());
                if (path != null && "GET".equals(request.getMethod())) {
                    try {
                        String mime = OfflineAssets.mime(path);
                        String encoding = mime.startsWith("text/") || "application/json".equals(mime) ? "UTF-8" : null;
                        return new WebResourceResponse(mime, encoding, 200, "OK",
                                Collections.singletonMap("Content-Security-Policy",
                                        "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; "
                                        + "style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; "
                                        + "object-src 'none'; frame-src 'none'; base-uri 'none'"),
                                getAssets().open(path));
                    } catch (IOException missing) {
                        // Return an explicit error below. Null would open a network connection.
                    }
                }
                return new WebResourceResponse("text/plain", "UTF-8", 404, "Not found",
                        Collections.emptyMap(), new ByteArrayInputStream(new byte[0]));
            }
        });
        console.setWebChromeClient(new WebChromeClient() {
            @Override public boolean onShowFileChooser(WebView view, ValueCallback<Uri[]> callback,
                                                       FileChooserParams params) {
                if (selection != null) selection.onReceiveValue(null);
                selection = callback;
                try {
                    startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT)
                            .addCategory(Intent.CATEGORY_OPENABLE).setType("*/*"), PICK);
                } catch (ActivityNotFoundException unavailable) {
                    finishSelection(null);
                }
                return true;
            }
        });
        if (Build.VERSION.SDK_INT >= 33) {
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                    android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT, this::back);
        }
        console.loadUrl(page);
    }

    private void finishSelection(Uri uri) {
        if (selection == null) return;
        ValueCallback<Uri[]> pending = selection;
        selection = null;
        pending.onReceiveValue(uri != null && "content".equals(uri.getScheme()) ? new Uri[] {uri} : null);
    }

    @Override protected void onActivityResult(int code, int result, Intent data) {
        super.onActivityResult(code, result, data);
        if (code == PICK) finishSelection(result == RESULT_OK && data != null ? data.getData() : null);
    }

    private void back() {
        if (console != null && console.canGoBack()) console.goBack();
        else finish();
    }

    @Override public void onBackPressed() { back(); }

    @Override protected void onPause() {
        if (console != null) console.onPause();
        super.onPause();
    }

    @Override protected void onResume() {
        super.onResume();
        if (console != null) console.onResume();
    }

    @Override protected void onDestroy() {
        finishSelection(null);
        if (console != null) {
            console.stopLoading();
            console.destroy();
            console = null;
        }
        super.onDestroy();
    }
}
