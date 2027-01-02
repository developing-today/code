package today.developing.pmconsole;

import android.app.Activity;
import android.content.Intent;
import android.content.pm.PackageInfo;
import android.net.Uri;
import android.os.Bundle;
import android.view.View;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

import org.json.JSONObject;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;

/** Icon color selector and app updates, like iD Launchpad's Appearance
 * and Updates. Reached from the icon long-press shortcut or
 * pmconsole://appearance. */
public class AppearanceActivity extends Activity {
    private static final String VERSION_URL =
            "https://github.com/developing-today/code/releases/download/"
                    + "pm-console-android/version.json";
    private static final String APK_URL =
            "https://github.com/developing-today/code/releases/download/"
                    + "pm-console-android/pm-console.apk";

    private TextView updateStatus;
    private Button installButton;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        int pad = (int) (20 * getResources().getDisplayMetrics().density);
        root.setPadding(pad, pad, pad, pad);

        TextView title = new TextView(this);
        title.setText("Icon color");
        title.setTextSize(22);
        root.addView(title);
        TextView note = new TextView(this);
        note.setText("The launcher icon follows your pick. Amber is the default.");
        root.addView(note);

        String current = MarkColor.stored(this);
        for (String color : MarkColor.COLORS) {
            Button b = new Button(this);
            b.setText((color.equals(current) ? "● " : "○ ")
                    + Character.toUpperCase(color.charAt(0)) + color.substring(1)
                    + (color.equals(MarkColor.DEFAULT) ? " (default)" : ""));
            b.setOnClickListener(v -> {
                MarkColor.store(this, color);
                recreate();
            });
            root.addView(b);
        }

        TextView updates = new TextView(this);
        updates.setText("\nUpdates");
        updates.setTextSize(22);
        root.addView(updates);
        updateStatus = new TextView(this);
        updateStatus.setText("Installed: " + installedVersion() + ". Checking…");
        root.addView(updateStatus);
        installButton = new Button(this);
        installButton.setText("Download and install update");
        installButton.setVisibility(View.GONE);
        installButton.setOnClickListener(v ->
                startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(APK_URL))));
        root.addView(installButton);
        Button recheck = new Button(this);
        recheck.setText("Check again");
        recheck.setOnClickListener(v -> checkForUpdate());
        root.addView(recheck);

        ScrollView scroll = new ScrollView(this);
        scroll.addView(root);
        setContentView(scroll);
        checkForUpdate();
    }

    private long installedCode() {
        try {
            PackageInfo info = getPackageManager().getPackageInfo(getPackageName(), 0);
            return info.getLongVersionCode();
        } catch (Exception e) {
            return 0;
        }
    }

    private String installedVersion() {
        try {
            PackageInfo info = getPackageManager().getPackageInfo(getPackageName(), 0);
            return info.versionName + " (" + info.getLongVersionCode() + ")";
        } catch (Exception e) {
            return "unknown";
        }
    }

    private void checkForUpdate() {
        updateStatus.setText("Installed: " + installedVersion() + ". Checking…");
        new Thread(() -> {
            String message;
            boolean newer = false;
            try {
                HttpURLConnection conn = (HttpURLConnection) new URL(VERSION_URL).openConnection();
                conn.setConnectTimeout(10000);
                conn.setReadTimeout(10000);
                StringBuilder body = new StringBuilder();
                try (BufferedReader in = new BufferedReader(new InputStreamReader(
                        conn.getInputStream(), StandardCharsets.UTF_8))) {
                    String line;
                    while ((line = in.readLine()) != null) body.append(line);
                }
                JSONObject json = new JSONObject(body.toString());
                long code = json.getLong("code");
                String name = json.optString("name", String.valueOf(code));
                newer = code > installedCode();
                message = newer
                        ? "Update available: " + name + " (" + code + "). Installed: "
                                + installedVersion() + "."
                        : "Up to date: " + installedVersion() + " is the newest build.";
            } catch (Exception e) {
                message = "Could not check for updates: " + e.getMessage()
                        + ". Installed: " + installedVersion() + ".";
            }
            final String shown = message;
            final boolean showInstall = newer;
            runOnUiThread(() -> {
                updateStatus.setText(shown);
                installButton.setVisibility(showInstall ? View.VISIBLE : View.GONE);
            });
        }).start();
    }
}
