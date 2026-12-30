package today.developing.id.launchpad;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.os.Bundle;
import android.provider.Settings;
import android.view.View;
import android.widget.Button;
import android.widget.CheckBox;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.ScrollView;
import android.widget.TextView;

import org.json.JSONException;

import java.io.IOException;
import java.text.DateFormat;
import java.util.Date;
import java.util.Locale;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** Launcher-owned update controls. No intents, shared links or web content can select an APK. */
final class AppUpdates {
    private final Activity host;
    private final Button badge;
    private final SharedPreferences prefs;
    private final ExecutorService io = Executors.newSingleThreadExecutor();
    private UpdateArchive archive;
    private UpdateRelease latest;
    private AlertDialog dialog;
    private TextView message;
    private ProgressBar progress;
    private Button action, check;
    private String waiting, status = "";
    private boolean busy, measuring, resumed, closed;

    AppUpdates(Activity host, Button badge, Bundle state) {
        this.host = host;
        this.badge = badge;
        prefs = host.getSharedPreferences("app-updates.v1", Activity.MODE_PRIVATE);
        if (UpdateRelease.PACKAGE.equals(host.getPackageName())) {
            try { archive = new UpdateArchive(host); }
            catch (PackageManager.NameNotFoundException unavailable) { /* Hide if Android cannot identify us. */ }
        }
        if (archive == null) {
            badge.setVisibility(View.GONE);
            return;
        }
        try { latest = UpdateRelease.parse(prefs.getString("release", "")); }
        catch (JSONException missing) { latest = null; }
        if (!available()) io.execute(archive::prune);
        if (state != null && state.getBoolean("showUpdates")) {
            waiting = state.getString("updatePermission");
            open();
        }
        render();
    }

    static boolean isUpdateAvailable(UpdateRelease latest, long installedCode) {
        return latest != null && latest.code > installedCode;
    }

    static String badgeLabel(UpdateRelease latest, long installedCode) {
        return isUpdateAvailable(latest, installedCode) ? "↑ Update" : "Updates";
    }

    static String badgeDescription(UpdateRelease latest, long installedCode) {
        return isUpdateAvailable(latest, installedCode)
                ? "Update Launchpad to " + latest.version : "App updates";
    }

    /** Action button label for an available update, pure for JVM testing. */
    static String actionLabel(UpdateRelease release, boolean cached, Locale locale) {
        if (release == null) return "";
        Locale effective = locale != null ? locale : Locale.getDefault();
        return cached ? "Install " + release.version
                : String.format(effective, "Download %s  ·  %.1f MB", release.version, release.size / 1e6);
    }

    /** Header caption showing the installed Launchpad version, pure for JVM testing. */
    static String installedCaption(String version) {
        return "Installed  ·  ID Launchpad " + (version == null ? "" : version);
    }

    /** True when returning from Android install-permission settings should resume the pending install. */
    static boolean shouldResumeInstall(String waitingHash, UpdateRelease latest, long installedCode) {
        return waitingHash != null
                && isUpdateAvailable(latest, installedCode)
                && waitingHash.equals(latest.hash);
    }

    /** Composes the dialog body message, letting an active status override the cached outcome. */
    static String dialogMessage(String status, UpdateRelease latest, long installedCode,
                                long lastSuccessMs, DateFormat format) {
        if (status != null && !status.isEmpty()) return status;
        String description = outcomeMessage(false, latest, installedCode);
        if (lastSuccessMs > 0) {
            DateFormat effective = format != null
                    ? format
                    : DateFormat.getDateTimeInstance(DateFormat.SHORT, DateFormat.SHORT);
            description += "\nLast checked " + effective.format(new Date(lastSuccessMs));
        }
        return description;
    }

    private boolean available() {
        return archive != null && isUpdateAvailable(latest, archive.installed);
    }

    /** The check outcome's user-facing message, pure so JVM tests can pin
     * every branch of the state machine. A failed check outranks any cached
     * release state; a malformed cached release parses to null upstream and
     * lands on the no-release branch. */
    static String outcomeMessage(boolean failed, UpdateRelease latest, long installedCode) {
        if (failed) return "Couldn't check for updates. Try again when connected.";
        if (latest == null) return "Check for a newer release.";
        return isUpdateAvailable(latest, installedCode)
                ? "Version " + latest.version + " available." : "You're up to date.";
    }

    void open() {
        if (closed || archive == null || dialog != null) return;
        LinearLayout body = new LinearLayout(host);
        body.setOrientation(LinearLayout.VERTICAL);
        int pad = Math.round(20 * host.getResources().getDisplayMetrics().density);
        body.setPadding(pad, pad, pad, 0);
        ScrollView scroll = new ScrollView(host);
        scroll.addView(body);
        TextView installed = new TextView(host);
        installed.setText(installedCaption(archive.version));
        installed.setTextColor(0xffaec2d4);
        body.addView(installed);
        message = new TextView(host);
        message.setPadding(0, pad / 2, 0, pad / 2);
        message.setTextSize(16);
        message.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        body.addView(message);
        progress = new ProgressBar(host, null, android.R.attr.progressBarStyleHorizontal);
        body.addView(progress);
        action = new Button(host);
        action.setAllCaps(false);
        body.addView(action);
        check = new Button(host);
        check.setText("Check for updates");
        check.setAllCaps(false);
        check.setOnClickListener(v -> refresh());
        body.addView(check);
        CheckBox daily = new CheckBox(host);
        daily.setText("Check GitHub daily when I open Launchpad");
        daily.setChecked(prefs.getBoolean("daily", true));
        daily.setOnCheckedChangeListener((v, on) -> prefs.edit().putBoolean("daily", on).apply());
        body.addView(daily);
        dialog = new AlertDialog.Builder(host).setTitle("App updates").setView(scroll)
                .setNegativeButton("Close", null).show();
        dialog.setOnDismissListener(d -> { dialog = null; waiting = null; });
        render();
        // A manual visit checks even when the scheduled check ran earlier today.
        if (waiting == null && !busy && !available()) refresh();
    }

    private void render() {
        boolean update = available();
        badge.setText(badgeLabel(latest, archive.installed));
        badge.setTextColor(update ? 0xff70e1c2 : 0xfff2f6fa);
        NativeAppearance.applyRow(host, badge);
        badge.setContentDescription(badgeDescription(latest, archive.installed));
        if (dialog == null) return;
        long success = prefs.getLong("success", 0);
        message.setText(dialogMessage(status, latest, archive.installed, success, null));
        check.setEnabled(!busy);
        action.setVisibility(update && !busy ? View.VISIBLE : View.GONE);
        progress.setVisibility(busy ? View.VISIBLE : View.GONE);
        progress.setIndeterminate(!measuring);
        if (update && !busy) {
            boolean ready = archive.cached(latest);
            action.setText(actionLabel(latest, ready, Locale.getDefault()));
            action.setOnClickListener(v -> {
                if (busy) return;
                if (ready) install(false);
                else download();
            });
        }
    }

    private void begin(String text, boolean measuring) {
        busy = true;
        status = text;
        this.measuring = measuring;
        render();
        if (progress != null && measuring) progress.setProgress(0);
    }

    private void finish(String text) {
        busy = false;
        status = text;
        render();
    }

    private void post(Runnable callback) {
        host.runOnUiThread(() -> {
            if (!closed && !host.isDestroyed() && !host.isFinishing()) callback.run();
        });
    }

    private void refresh() {
        if (busy || closed || io.isShutdown()) return;
        long now = System.currentTimeMillis();
        prefs.edit().putLong("attempt", now).apply();
        begin("Checking GitHub for updates…", false);
        io.execute(() -> {
            try {
                UpdateRelease result = UpdateRelease.latest();
                post(() -> {
                    latest = result;
                    prefs.edit().putLong("success", now).putString("release", result.metadata()).apply();
                    finish("");
                });
            } catch (IOException | JSONException | RuntimeException failure) {
                post(() -> finish(outcomeMessage(true, null, 0)));
            }
        });
    }

    private void download() {
        UpdateRelease release = latest;
        if (release == null || busy || closed || io.isShutdown()) return;
        begin("Downloading " + release.version + "…", true);
        io.execute(() -> {
            try {
                archive.download(release, value -> post(() -> {
                    if (dialog != null) progress.setProgress(value);
                }));
                post(() -> finish("Update verified. Tap Install and, if asked, allow updates from ID Launchpad in Android settings."));
            } catch (IOException | RuntimeException failure) {
                post(() -> finish("Couldn't download or verify the update. Check your connection and free space."));
            }
        });
    }

    private void install(boolean returning) {
        if (latest == null || closed || io.isShutdown()) return;
        if (!archive.cached(latest)) {
            finish("The saved update is missing. Download it again.");
            return;
        }
        try {
            if (!host.getPackageManager().canRequestPackageInstalls()) {
                if (returning) {
                    finish("To install, allow ID Launchpad to install apps from this source in Android settings.");
                    return;
                }
                waiting = latest.hash;
                host.startActivity(new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                        Uri.parse("package:" + host.getPackageName())));
                return;
            }
        } catch (RuntimeException unavailable) {
            waiting = null;
            finish("Android couldn't open install settings. Check this device's app installation permissions.");
            return;
        }
        UpdateRelease release = latest;
        AlertDialog request = dialog;
        begin("Verifying update…", false);
        io.execute(() -> {
            try {
                Intent installer = archive.installer(release);
                post(() -> {
                    finish("Verified. Tap Install to reopen Android's installer.");
                    if (resumed && dialog == request) {
                        try { host.startActivity(installer); }
                        catch (RuntimeException blocked) { finish("This device couldn't open the Android installer."); }
                    }
                });
            } catch (IOException | RuntimeException failure) {
                post(() -> finish("Couldn't verify the saved update. Download it again."));
            }
        });
    }

    void save(Bundle state) {
        if (state == null) return;
        state.putBoolean("showUpdates", dialog != null);
        state.putString("updatePermission", waiting);
    }

    void resume() {
        if (closed) return;
        resumed = true;
        if (archive == null || busy) return;
        if (waiting != null) {
            String expected = waiting;
            waiting = null;
            if (shouldResumeInstall(expected, latest, archive.installed)) install(true);
            else finish("");
        } else if (UpdateRelease.due(prefs.getBoolean("daily", true), System.currentTimeMillis(),
                prefs.getLong("attempt", 0), prefs.getLong("success", 0))) refresh();
    }

    void pause() { resumed = false; }

    void close() {
        closed = true;
        if (dialog != null) dialog.dismiss();
        io.shutdownNow();
    }
}
