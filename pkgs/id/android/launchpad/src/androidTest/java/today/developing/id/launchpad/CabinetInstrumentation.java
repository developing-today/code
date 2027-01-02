package today.developing.id.launchpad;

import android.app.Activity;
import android.app.Instrumentation;
import android.content.Intent;
import android.os.Bundle;
import android.os.SystemClock;
import android.view.View;
import android.view.ViewGroup;
import android.webkit.WebView;

import org.json.JSONArray;
import org.json.JSONObject;
import org.json.JSONTokener;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.util.HashSet;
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
                    || observed.getString("firstTitle").trim().isEmpty()
                    || !observed.getString("firstMeta").matches("(?s).*License: \\S.+ · Author: \\S.*")
                    || !observed.getString("saved").startsWith("Saved state ")
                    || observed.getInt("stepDraws") != 1 || observed.getInt("restoreDraws") != 1
                    || !observed.getBoolean("sameFrame")
                    || !"Restored saved state.".equals(observed.getString("restored"))) {
                throw new AssertionError(id + " failed step, restore or first-use attribution");
            }
            checkNotices(observed);
        } finally {
            runOnMainSync(activity::finish);
            waitForIdleSync();
        }
    }

    // Check all families against packaged license files, independently
    // of the runtime renderer. Three machine profiles share their family.
    private void checkNotices(JSONObject observed) throws Exception {
        JSONArray rows = observed.getJSONArray("notices");
        HashSet<String> seen = new HashSet<>();
        if (rows.length() != 22) throw new AssertionError("Expected 22 notices");
        for (String id : CatalogRouting.MACHINES) {
            String family = switch (id) {
                case "superchip", "xochip" -> "chip8";
                case "gbc" -> "gb";
                default -> id;
            };
            if (!seen.add(family)) continue;
            String name = family.equals("chip8") ? "chip8-archive" : family;
            StringBuilder json = new StringBuilder();
            try (BufferedReader input = new BufferedReader(new InputStreamReader(
                    getTargetContext().getAssets().open("try/platforms/notices/" + name + ".json"),
                    StandardCharsets.UTF_8))) {
                for (String line; (line = input.readLine()) != null;) json.append(line).append('\n');
            }
            JSONObject expected = new JSONObject(json.toString());
            String title = family + " — " + expected.getString("component");
            String license = "(" + expected.getString("spdx") + ")";
            String credit = expected.getString("attribution").trim();
            int matches = 0;
            for (int i = 0; i < rows.length(); i++) {
                JSONObject row = rows.getJSONObject(i);
                if (title.equals(row.getString("title")) && license.equals(row.getString("spdx"))
                        && !credit.isEmpty() && row.getString("credit").startsWith(credit)) matches++;
            }
            if (matches != 1) throw new AssertionError("Attribution mismatch for " + family);
            if (family.equals("chip8")) {
                String full = expected.getString("licenseText").trim();
                if (full.isEmpty() || !full.equals(observed.getString("licenseText"))) {
                    throw new AssertionError("Incomplete CC0 license");
                }
            }
        }
        if (seen.size() != 22) throw new AssertionError("Unexpected family count");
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
              if (state === 'ready' && document.querySelector('[data-first-load-notice]') &&
                  document.querySelectorAll('#notices-mount .notice-item').length === 22) return 'ready';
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
              const read = (node, key) => node.querySelector(key)?.textContent?.trim() || '';
              const first = document.querySelector('[data-first-load-notice]');
              const firstTitle = read(first, '.id-first-load-title');
              const firstMeta = read(first, '.id-first-load-meta');
              const notices = [...document.querySelectorAll('#notices-mount .notice-item')].map(row => ({
                title: read(row, '.notice-header strong'), spdx: read(row, '.notice-spdx'),
                credit: read(row, '.notice-meta'),
              }));
              const licenseText = read(document, '#notices-mount .notice-license-text');
              click('pause');
              const canvas = el('vm-screen');
              const ctx = canvas.getContext('2d');
              const before = canvas.toDataURL();
              const saved = click('save');
              const paint = ctx.putImageData;
              let draws = 0;
              ctx.putImageData = function(...args) { draws++; return paint.apply(this, args); };
              try {
                click('step');
                const stepDraws = draws;
                const mode = status.dataset.mode;
                const restored = click('restore');
                return JSON.stringify({href: location.href, system: el('system-select').value,
                  firstTitle, firstMeta, notices, licenseText, saved, mode, restored,
                  stepDraws, restoreDraws: draws - stepDraws, sameFrame: canvas.toDataURL() === before});
              } finally { ctx.putImageData = paint; }
            })()
            """;
}
