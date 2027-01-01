package today.developing.id.vmprobe;

import android.app.Activity;
import android.app.ActivityManager;
import android.os.BatteryManager;
import android.os.Build;
import android.os.Bundle;
import android.os.Debug;
import android.os.PowerManager;
import android.os.Process;
import android.os.SystemClock;
import android.webkit.WebView;
import android.webkit.WebViewClient;

import org.json.JSONArray;
import org.json.JSONObject;
import org.json.JSONTokener;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;

/** Runs only the generated first-party asset. No network permission, JS bridge or intent inputs. */
public final class ProbeActivity extends Activity {
    private final JSONArray samples = new JSONArray();
    private WebView view;
    private long start;
    private File output;
    private boolean finished;

    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        output = new File(getFilesDir(), "result.json");
        try {
            Files.deleteIfExists(output.toPath());
            start = SystemClock.elapsedRealtime();
            getWindow().addFlags(android.view.WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            view = new WebView(this);
            view.getSettings().setAllowFileAccess(false);
            view.getSettings().setAllowContentAccess(false);
            view.getSettings().setBlockNetworkLoads(true);
            view.getSettings().setJavaScriptEnabled(true);
            view.setWebViewClient(new WebViewClient());
            setContentView(view);
            try (InputStream in = getAssets().open("index.html")) {
                ByteArrayOutputStream bytes = new ByteArrayOutputStream();
                byte[] buffer = new byte[8192];
                for (int n; (n = in.read(buffer)) != -1;) bytes.write(buffer, 0, n);
                view.loadDataWithBaseURL("https://vm-probe.invalid/", bytes.toString("UTF-8"),
                        "text/html", "UTF-8", null);
            }
            poll();
        } catch (Exception e) {
            throw new IllegalStateException("Cannot start local probe", e);
        }
    }

    private void poll() {
        if (finished || isFinishing() || isDestroyed()) return;
        if (SystemClock.elapsedRealtime() - start > 120000) throw new IllegalStateException("probe timeout");
        try {
            PowerManager pm = getSystemService(PowerManager.class);
            BatteryManager battery = getSystemService(BatteryManager.class);
            int current = battery.getIntProperty(BatteryManager.BATTERY_PROPERTY_CURRENT_NOW);
            long energy = battery.getLongProperty(BatteryManager.BATTERY_PROPERTY_ENERGY_COUNTER);
            samples.put(new JSONObject().put("elapsedMs", SystemClock.elapsedRealtime() - start)
                    .put("hostCpuMs", Process.getElapsedCpuTime()).put("hostPssKiB", Debug.getPss())
                    .put("thermalStatus", Build.VERSION.SDK_INT >= 29 ? pm.getCurrentThermalStatus() : JSONObject.NULL)
                    .put("batteryCurrentMicroA", current == Integer.MIN_VALUE ? JSONObject.NULL : current)
                    .put("batteryEnergyNWh", energy == Long.MIN_VALUE ? JSONObject.NULL : energy));
        } catch (Exception e) {
            throw new IllegalStateException("Cannot sample device", e);
        }
        view.evaluateJavascript("JSON.stringify(window.probeResult || null)", raw -> {
            if (finished || isFinishing() || isDestroyed()) return;
            try {
                Object decoded = new JSONTokener(raw).nextValue();
                if (!(decoded instanceof String) || decoded.equals("null")) {
                    view.postDelayed(this::poll, 500);
                    return;
                }
                JSONObject result = new JSONObject((String) decoded);
                ActivityManager.MemoryInfo memory = new ActivityManager.MemoryInfo();
                getSystemService(ActivityManager.class).getMemoryInfo(memory);
                result.put("host", "android-webview").put("model", Build.MANUFACTURER + " " + Build.MODEL)
                        .put("build", Build.ID).put("os", "Android " + Build.VERSION.RELEASE + " " + Build.SUPPORTED_ABIS[0])
                        .put("runtime", WebView.getCurrentWebViewPackage().versionName)
                        .put("cpuCount", Runtime.getRuntime().availableProcessors()).put("memoryBytes", memory.totalMem)
                        .put("samples", samples);
                File temp = new File(getFilesDir(), "pending.json");
                try (FileOutputStream stream = new FileOutputStream(temp)) {
                    stream.write(result.toString().getBytes(StandardCharsets.UTF_8));
                }
                Files.move(temp.toPath(), output.toPath(), StandardCopyOption.ATOMIC_MOVE);
                finished = true;
                setTitle(result.has("error") ? "Probe failed" : "Capture saved");
            } catch (Exception e) {
                throw new IllegalStateException("Cannot store measurement", e);
            }
        });
    }

    @Override protected void onDestroy() {
        finished = true;
        if (view != null) view.destroy();
        super.onDestroy();
    }
}
