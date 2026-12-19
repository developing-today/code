package today.developing.id.launchpad;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.SharedPreferences;
import android.graphics.drawable.GradientDrawable;
import android.os.Build;
import android.view.Gravity;
import android.view.View;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.webkit.WebChromeClient;
import android.webkit.WebView;
import android.widget.Button;
import android.widget.CheckBox;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.SeekBar;
import android.widget.TextView;
import android.widget.Toast;

/** Shared online and installed viewer controls. The page gets no native JS interface. */
final class ViewerControls {
    private final Activity host;
    private final LinearLayout root, toolbar;
    private final SharedPreferences prefs;
    private final WebView web;
    private final int originalZoom;
    private boolean full;
    private int originalBehavior = -1, originalUi;
    private View custom;
    private WebChromeClient.CustomViewCallback callback;

    ViewerControls(Activity host, LinearLayout root, LinearLayout toolbar, WebView web) {
        this.host = host;
        this.root = root;
        this.toolbar = toolbar;
        this.web = web;
        originalZoom = web.getSettings().getTextZoom();
        prefs = host.getSharedPreferences("viewer.v1", Activity.MODE_PRIVATE);
    }

    private static int dp(View view, int value) {
        return Math.round(value * view.getResources().getDisplayMetrics().density);
    }

    static Button action(LinearLayout bar, String name, float weight, Runnable handler) {
        Button button = new Button(bar.getContext());
        button.setText(name);
        button.setTextSize(13);
        button.setAllCaps(false);
        button.setMaxLines(2);
        button.setMinWidth(0);
        button.setMinimumWidth(0);
        button.setMinHeight(dp(bar, 48));
        button.setPadding(0, dp(bar, 3), 0, dp(bar, 3));
        button.setTextColor(0xfff2f6fa);
        GradientDrawable card = new GradientDrawable();
        card.setCornerRadius(dp(bar, 10));
        card.setColor(0xff1b2936);
        button.setBackground(new android.graphics.drawable.RippleDrawable(
                android.content.res.ColorStateList.valueOf(0x4070e1c2), card, null));
        button.setOnClickListener(v -> handler.run());
        LinearLayout.LayoutParams slot = new LinearLayout.LayoutParams(0, -2, weight);
        int gap = dp(bar, 2);
        slot.setMargins(gap, gap, gap, gap);
        bar.addView(button, slot);
        return button;
    }

    /** A recreated activity's saved flag wins over the start-full preference;
     * with no saved state the preference decides. Pure, so tests can pin it. */
    static boolean initialFull(Boolean saved, boolean startFull) {
        return saved != null ? saved : startFull;
    }

    boolean isFull() { return full; }

    void openPlayer() {
        restoreInitial(null);
    }

    /** Apply the initial immersive state without the expand() toast:
     * recreation must be silent, and a saved windowed state must not expand. */
    void restoreInitial(Boolean saved) {
        if (initialFull(saved, prefs.getBoolean("startFull", false))) setFull(true);
    }

    void expand() {
        setFull(true);
        Toast.makeText(host, "Use Back to exit full screen", Toast.LENGTH_SHORT).show();
    }

    void showCustom(View view, WebChromeClient.CustomViewCallback done) {
        if (custom != null || view.getParent() != null) {
            done.onCustomViewHidden();
            return;
        }
        custom = view;
        callback = done;
        web.setVisibility(View.GONE);
        root.addView(custom, new LinearLayout.LayoutParams(-1, 0, 1));
        setFull(true);
    }

    void hideCustom() {
        if (custom == null) return;
        root.removeView(custom);
        custom = null;
        callback = null;
        web.setVisibility(View.VISIBLE);
        setFull(false);
    }

    boolean exit() {
        if (!full) return false;
        if (custom != null) {
            WebChromeClient.CustomViewCallback done = callback;
            hideCustom();
            done.onCustomViewHidden();
        } else setFull(false);
        return true;
    }

    @SuppressWarnings("deprecation")
    private void setFull(boolean enabled) {
        if (enabled == full) return;
        if (enabled && Build.VERSION.SDK_INT < 30)
            originalUi = host.getWindow().getDecorView().getSystemUiVisibility();
        full = enabled;
        toolbar.setVisibility(enabled ? View.GONE : View.VISIBLE);
        root.setKeepScreenOn(full && prefs.getBoolean("keepAwake", false));
        if (root.isAttachedToWindow()) bars();
        else root.post(() -> { if (full) bars(); });
    }

    void resume() {
        apply();
        if (full && root.isAttachedToWindow()) bars();
    }

    @SuppressWarnings("deprecation")
    private void bars() {
        Window window = host.getWindow();
        if (Build.VERSION.SDK_INT >= 30) {
            WindowInsetsController control = window.getInsetsController();
            if (control == null) return;
            if (full) {
                if (originalBehavior < 0) originalBehavior = control.getSystemBarsBehavior();
                control.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
                control.hide(WindowInsets.Type.systemBars());
            } else {
                if (originalBehavior >= 0) control.setSystemBarsBehavior(originalBehavior);
                originalBehavior = -1;
                control.show(WindowInsets.Type.systemBars());
            }
        } else {
            window.getDecorView().setSystemUiVisibility(full
                    ? View.SYSTEM_UI_FLAG_FULLSCREEN | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                      | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY : originalUi);
        }
        root.requestApplyInsets();
    }

    private void apply() {
        int scale = prefs.getInt("textScale", 100);
        int zoom = Math.round(originalZoom * scale / 100f);
        if (zoom != web.getSettings().getTextZoom()) web.getSettings().setTextZoom(zoom);
        root.setKeepScreenOn(full && prefs.getBoolean("keepAwake", false));
    }

    void settings() {
        ScrollView scroll = new ScrollView(host);
        LinearLayout content = new LinearLayout(host);
        content.setOrientation(LinearLayout.VERTICAL);
        int inset = dp(root, 18);
        content.setPadding(inset, inset, inset, 0);
        scroll.addView(content);
        TextView label = new TextView(host);
        label.setGravity(Gravity.CENTER);
        label.setTextSize(16);
        content.addView(label);
        SeekBar size = new SeekBar(host);
        size.setContentDescription("Text size");
        size.setMax(13);
        size.setProgress((prefs.getInt("textScale", 100) - 85) / 5);
        label.setText("Text size · " + (85 + size.getProgress() * 5) + "%");
        size.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            @Override public void onProgressChanged(SeekBar slider, int value, boolean byUser) {
                label.setText("Text size · " + (85 + value * 5) + "%");
            }
            @Override public void onStartTrackingTouch(SeekBar slider) {}
            @Override public void onStopTrackingTouch(SeekBar slider) {}
        });
        content.addView(size, new LinearLayout.LayoutParams(-1, dp(root, 48)));
        CheckBox start = new CheckBox(host);
        start.setText("Open players in full screen");
        start.setChecked(prefs.getBoolean("startFull", false));
        content.addView(start);
        CheckBox awake = new CheckBox(host);
        awake.setText("Keep screen awake in full screen");
        awake.setChecked(prefs.getBoolean("keepAwake", false));
        content.addView(awake);
        TextView hint = new TextView(host);
        hint.setPadding(0, dp(root, 10), 0, 0);
        hint.setText("Applies to Live and Offline views on this device. Use Android Back to exit full screen.");
        content.addView(hint);
        new AlertDialog.Builder(host).setTitle("View settings").setView(scroll)
                .setNeutralButton("Reset", (dialog, which) -> {
                    prefs.edit().remove("textScale").remove("startFull").remove("keepAwake").apply();
                    apply();
                })
                .setNegativeButton("Cancel", null)
                .setPositiveButton("Save", (dialog, which) -> {
                    prefs.edit().putInt("textScale", 85 + size.getProgress() * 5)
                            .putBoolean("startFull", start.isChecked())
                            .putBoolean("keepAwake", awake.isChecked()).apply();
                    apply();
                }).show();
    }

    void audioSettings(AudioBridge bridge, LaunchpadAudio audio) {
        showAudioDialog(host, root, bridge, audio, null);
    }

    static void showAudioDialog(
            Activity host,
            View anchor,
            AudioBridge bridge,
            LaunchpadAudio audio,
            Runnable onChange
    ) {
        AudioPreferences startPrefs = audio != null ? audio.preferences() : AudioPreferences.load(host);
        ScrollView scroll = new ScrollView(host);
        LinearLayout content = new LinearLayout(host);
        content.setOrientation(LinearLayout.VERTICAL);
        int inset = dp(anchor, 18);
        content.setPadding(inset, inset, inset, 0);
        scroll.addView(content);

        android.widget.CheckBox mute = new android.widget.CheckBox(host);
        mute.setText("Mute all sound & music");
        mute.setChecked(startPrefs.muted);
        content.addView(mute);

        TextView sfxLabel = new TextView(host);
        sfxLabel.setPadding(0, dp(anchor, 8), 0, 0);
        sfxLabel.setText("Sound effects · " + startPrefs.sfxPercent + "%");
        content.addView(sfxLabel);
        SeekBar sfxBar = new SeekBar(host);
        sfxBar.setContentDescription("Sound effects volume");
        sfxBar.setMax(100);
        sfxBar.setProgress(startPrefs.sfxPercent);
        sfxBar.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            @Override public void onProgressChanged(SeekBar s, int value, boolean byUser) {
                sfxLabel.setText("Sound effects · " + value + "%");
            }
            @Override public void onStartTrackingTouch(SeekBar s) {}
            @Override public void onStopTrackingTouch(SeekBar s) {}
        });
        content.addView(sfxBar, new LinearLayout.LayoutParams(-1, dp(anchor, 44)));

        TextView musicLabel = new TextView(host);
        musicLabel.setPadding(0, dp(anchor, 6), 0, 0);
        musicLabel.setText("Background music · " + startPrefs.musicPercent + "%");
        content.addView(musicLabel);
        SeekBar musicBar = new SeekBar(host);
        musicBar.setContentDescription("Background music volume");
        musicBar.setMax(100);
        musicBar.setProgress(startPrefs.musicPercent);
        musicBar.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            @Override public void onProgressChanged(SeekBar s, int value, boolean byUser) {
                musicLabel.setText("Background music · " + value + "%");
            }
            @Override public void onStartTrackingTouch(SeekBar s) {}
            @Override public void onStopTrackingTouch(SeekBar s) {}
        });
        content.addView(musicBar, new LinearLayout.LayoutParams(-1, dp(anchor, 44)));

        CheckBox haptics = new CheckBox(host);
        haptics.setText("Haptic feedback");
        haptics.setChecked(startPrefs.haptics);
        content.addView(haptics);

        CheckBox captions = new CheckBox(host);
        captions.setText("Sound captions (accessibility)");
        captions.setChecked(startPrefs.captions);
        content.addView(captions);

        CheckBox reducedMotion = new CheckBox(host);
        reducedMotion.setText("Reduced audio motion (no ambient loops)");
        reducedMotion.setChecked(startPrefs.reducedMotion);
        content.addView(reducedMotion);

        new AlertDialog.Builder(host).setTitle("Sound & music").setView(scroll)
                .setNeutralButton("Test chime", (dialog, which) -> {
                    AudioPreferences probe = AudioPreferences.normalize(
                            false, sfxBar.getProgress() > 0, musicBar.getProgress() > 0,
                            Math.max(25, sfxBar.getProgress()), musicBar.getProgress(),
                            haptics.isChecked(), captions.isChecked(), reducedMotion.isChecked());
                    if (audio != null) {
                        audio.updatePreferences(probe);
                        audio.playCue("score", 1.0);
                        audio.haptic("medium");
                    }
                    if (bridge != null) bridge.sendPrefs(probe);
                    if (onChange != null) onChange.run();
                })
                .setNegativeButton("Cancel", null)
                .setPositiveButton("Save", (dialog, which) -> {
                    AudioPreferences next = AudioPreferences.normalize(
                            mute.isChecked(), sfxBar.getProgress() > 0, musicBar.getProgress() > 0,
                            sfxBar.getProgress(), musicBar.getProgress(),
                            haptics.isChecked(), captions.isChecked(), reducedMotion.isChecked());
                    if (audio != null) audio.updatePreferences(next);
                    else AudioPreferences.save(host, next);
                    if (bridge != null) bridge.sendPrefs(next);
                    if (onChange != null) onChange.run();
                }).show();
    }
}
