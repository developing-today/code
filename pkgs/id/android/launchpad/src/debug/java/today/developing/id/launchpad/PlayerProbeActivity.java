package today.developing.id.launchpad;

import android.annotation.SuppressLint;
import android.app.Activity;
import android.content.pm.PackageInfo;
import android.graphics.Bitmap;
import android.graphics.Rect;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.view.PixelCopy;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.TextView;

/**
 * Debug-only entry for the emulator player check (#24694).
 *
 * <p>{@code --es mode baseline} (the default) renders a standalone local
 * page in a plain WebView and checks, from the window's own pixels, that
 * it actually drew. It logs one {@code baseline} record under
 * {@link #TAG}: ok, blank, timeout, no-webview or renderer-gone. A failed
 * baseline means the device's renderer is broken, whatever any app does.
 *
 * <p>{@code --es mode play --es app <id>} opens the offline player for a
 * catalog app the way a Launchpad row does, download prompt included; the
 * player then logs its own records under {@link PlayerDiagnostics#TAG}.
 */
public final class PlayerProbeActivity extends Activity {
    static final String TAG = "IdLaunchpadProbe";
    private static final int FILL = 0xff2bd47c;
    private static final long SETTLE_MS = 1500;
    private static final long TIMEOUT_MS = 45_000;
    private static final String PAGE = "<!doctype html><html><head>"
            + "<meta name=\"viewport\" content=\"width=device-width\">"
            + "<style>html,body{margin:0;height:100%;background:#2bd47c}"
            + "canvas{position:fixed;inset:0;width:100%;height:100%}</style></head><body>"
            + "<canvas id=\"c\" width=\"64\" height=\"64\"></canvas><script>"
            + "var g=document.getElementById('c').getContext('2d');"
            + "g.fillStyle='#2bd47c';g.fillRect(0,0,64,64);document.title='rendered';"
            + "</script></body></html>";

    private final Handler main = new Handler(Looper.getMainLooper());
    private WebView view;
    private boolean done;

    @Override @SuppressLint("SetJavaScriptEnabled")
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        String mode = getIntent() == null ? null : getIntent().getStringExtra("mode");
        if ("play".equals(mode)) {
            String app = getIntent().getStringExtra("app");
            if (app == null || app.isEmpty()) app = "asteroids";
            TextView label = new TextView(this);
            label.setText("Player probe: " + PlayerDiagnostics.id(app));
            setContentView(label);
            Log.i(TAG, "play start app=" + PlayerDiagnostics.id(app));
            PlayerActivity.open(this, app);
            return;
        }
        try {
            view = new WebView(this);
        } catch (RuntimeException missing) {
            record("no-webview", "", -1, -1);
            return;
        }
        view.getSettings().setJavaScriptEnabled(true);
        view.getSettings().setAllowFileAccess(false);
        view.setWebViewClient(new WebViewClient() {
            @Override public void onPageFinished(WebView page, String url) {
                main.postDelayed(PlayerProbeActivity.this::sample, SETTLE_MS);
            }

            @Override public boolean onRenderProcessGone(WebView page, RenderProcessGoneDetail detail) {
                record("renderer-gone", "crashed=" + (detail != null && detail.didCrash()), -1, -1);
                if (view != null) {
                    view.destroy();
                    view = null;
                }
                return true;
            }
        });
        setContentView(view);
        main.postDelayed(() -> record("timeout", "", -1, -1), TIMEOUT_MS);
        view.loadDataWithBaseURL("https://appassets.androidplatform.net/probe/", PAGE, "text/html", "UTF-8", null);
    }

    private void sample() {
        if (done || view == null) return;
        view.evaluateJavascript("document.title", title -> {
            if (done || view == null || view.getWidth() <= 0 || view.getHeight() <= 0) return;
            int[] at = new int[2];
            view.getLocationInWindow(at);
            Rect area = new Rect(at[0], at[1], at[0] + view.getWidth(), at[1] + view.getHeight());
            Bitmap pixels = Bitmap.createBitmap(view.getWidth(), view.getHeight(), Bitmap.Config.ARGB_8888);
            PixelCopy.request(getWindow(), area, pixels, copy -> {
                double fill = copy == PixelCopy.SUCCESS ? fillFraction(pixels) : 0;
                boolean drew = copy == PixelCopy.SUCCESS && fill >= 0.9 && "\"rendered\"".equals(title);
                record(drew ? "ok" : "blank", "title=" + PlayerDiagnostics.clip(title), copy, fill);
            }, main);
        });
    }

    /** Share of a 10 by 10 grid of samples that match the page's fill colour. */
    private static double fillFraction(Bitmap pixels) {
        int hits = 0;
        for (int row = 0; row < 10; row++) {
            for (int col = 0; col < 10; col++) {
                int pixel = pixels.getPixel((2 * col + 1) * pixels.getWidth() / 20,
                        (2 * row + 1) * pixels.getHeight() / 20);
                if (near(pixel, FILL)) hits++;
            }
        }
        return hits / 100.0;
    }

    private static boolean near(int a, int b) {
        for (int shift = 0; shift <= 16; shift += 8) {
            if (Math.abs(((a >> shift) & 0xff) - ((b >> shift) & 0xff)) > 12) return false;
        }
        return true;
    }

    private void record(String outcome, String detail, int copy, double fill) {
        if (done) return;
        done = true;
        PackageInfo webview = WebView.getCurrentWebViewPackage();
        Log.i(TAG, "baseline outcome=" + outcome + " " + detail + " copy=" + copy
                + " fill=" + String.format(java.util.Locale.ROOT, "%.2f", fill)
                + " api=" + Build.VERSION.SDK_INT
                + " webview=" + (webview == null ? "none" : webview.packageName + "@" + webview.versionName));
        main.postDelayed(this::finish, 500);
    }

    @Override protected void onDestroy() {
        main.removeCallbacksAndMessages(null);
        if (view != null) {
            view.destroy();
            view = null;
        }
        super.onDestroy();
    }
}
