package today.developing.id.launchpad;

import android.app.Activity;
import android.app.Instrumentation;
import android.content.Intent;
import android.os.Bundle;
import android.os.SystemClock;
import android.view.View;
import android.view.ViewGroup;
import android.webkit.WebView;

import org.json.JSONObject;
import org.json.JSONTokener;

import java.util.TreeSet;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.TimeUnit;

/**
 * Run the production cartridge Activity in a disposable emulator. The probe
 * lives in a separate instrumentation APK. It never enables remote debugging
 * or adds a JavaScript interface to the application.
 */
public final class CabinetInstrumentation extends Instrumentation {
    @Override public void onCreate(Bundle arguments) {
        super.onCreate(arguments);
        start();
    }

    @Override public void onStart() {
        Bundle result = new Bundle();
        StringBuilder report = new StringBuilder();
        String current = "registry";
        try {
            TreeSet<String> ids = new TreeSet<>(CatalogRouting.MACHINES);
            if (ids.size() != 25) throw new AssertionError("Expected 25 machines, got " + ids.size());
            for (String id : ids) {
                current = id;
                exercise(id);
                report.append("CABINET_OK ").append(id).append('\n');
            }
            result.putString("stream", "\n" + report + "CABINET_WEBVIEW_OK 25\n");
            finish(Activity.RESULT_OK, result);
        } catch (Throwable failure) {
            result.putString("stream", "\n" + report + "CABINET_FAILURE " + current + " " + failure + "\n");
            finish(Activity.RESULT_CANCELED, result);
        }
    }

    private void exercise(String id) throws Exception {
        String path = "/try/system/" + id + "/";
        String page = MachineAssets.fromHosted(CatalogRouting.ORIGIN + path);
        if (!(MachineAssets.ORIGIN + path).equals(page)) throw new AssertionError("Wrong local route " + page);
        Intent request = new Intent(getTargetContext(), CartridgeActivity.class)
                .putExtra(CartridgeActivity.PAGE, page)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        Activity activity = startActivitySync(request);
        try {
            long deadline = SystemClock.elapsedRealtime() + 30000;
            String state = "";
            do {
                state = evaluate(activity, READY);
                if ("ready".equals(state)) break;
                SystemClock.sleep(150);
            } while (SystemClock.elapsedRealtime() < deadline);
            if (!"ready".equals(state)) throw new AssertionError("Not ready: " + state);
            String value = evaluate(activity, CHECK);
            JSONObject observed = new JSONObject(value);
            if (!page.equals(observed.getString("href")) || !id.equals(observed.getString("system"))
                    || !"supported".equals(observed.getString("mode"))
                    || !observed.getBoolean("notice") || !observed.getBoolean("license")
                    || !observed.getString("saved").startsWith("Saved state ")
                    || observed.getInt("draws") != 1 || !observed.getBoolean("samePixels")
                    || !"Restored saved state.".equals(observed.getString("restored"))) {
                throw new AssertionError(value);
            }
        } finally {
            runOnMainSync(activity::finish);
            waitForIdleSync();
        }
    }

    private String evaluate(Activity activity, String script) throws Exception {
        CompletableFuture<String> result = new CompletableFuture<>();
        runOnMainSync(() -> {
            ViewGroup content = activity.findViewById(android.R.id.content);
            View child = content == null ? null : content.getChildAt(0);
            if (child instanceof WebView) {
                ((WebView) child).evaluateJavascript(script, result::complete);
            } else {
                result.completeExceptionally(new AssertionError("No production WebView"));
            }
        });
        String raw = result.get(10, TimeUnit.SECONDS);
        return raw == null ? "null" : String.valueOf(new JSONTokener(raw).nextValue());
    }

    private static final String READY = """
            (() => {
              const state = document.body?.dataset.state;
              const status = document.getElementById('console-status');
              if (state === 'ready' && document.querySelector('[data-first-load-notice]')) return 'ready';
              return [state, status?.textContent, location.pathname].join(' ');
            })()
            """;

    // Require a real framebuffer write during single-step. A status string
    // and equal pixels alone would also pass for a disconnected control.
    private static final String CHECK = """
            (() => {
              const el = id => document.getElementById(id);
              const status = el('console-status');
              const click = name => { el('btn-' + name).click(); return status.textContent; };
              click('pause');
              const canvas = el('vm-screen');
              const ctx = canvas.getContext('2d');
              const before = canvas.toDataURL();
              const saved = click('save');
              const paint = ctx.putImageData;
              let draws = 0;
              ctx.putImageData = function(...args) { draws++; return paint.apply(this, args); };
              try { click('step'); } finally { ctx.putImageData = paint; }
              const mode = status.dataset.mode;
              const restored = click('restore');
              return JSON.stringify({href: location.href, system: el('system-select').value,
                notice: !!document.querySelector('[data-first-load-notice]'),
                license: !!document.querySelector('#notices-mount .notice-license-text'),
                saved, mode, restored, draws, samePixels: canvas.toDataURL() === before});
            })()
            """;
}
