package today.developing.id.launchpad;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.SharedPreferences;
import android.graphics.drawable.GradientDrawable;
import android.os.Build;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewConfiguration;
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
    private final ViewerControlsVisibility visibility;
    private final int touchSlop;
    private float touchDownX, touchDownY;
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
        touchSlop = ViewConfiguration.get(host).getScaledTouchSlop();
        prefs = host.getSharedPreferences("viewer.v1", Activity.MODE_PRIVATE);
        visibility = new ViewerControlsVisibility(new ViewerControlsVisibility.Scheduler() {
            @Override public void postDelayed(Runnable action, long delayMillis) {
                root.postDelayed(action, delayMillis);
            }
            @Override public void removeCallbacks(Runnable action) { root.removeCallbacks(action); }
        }, visible -> toolbar.setVisibility(visible ? View.VISIBLE : View.GONE));
        web.setOnTouchListener((view, event) -> {
            if (event.getAction() == MotionEvent.ACTION_DOWN) {
                touchDownX = event.getX();
                touchDownY = event.getY();
            } else if (event.getAction() == MotionEvent.ACTION_UP
                    && Math.abs(event.getX() - touchDownX) <= touchSlop
                    && Math.abs(event.getY() - touchDownY) <= touchSlop) {
                visibility.toggleFromTap();
            }
            return false;
        });
    }

    void menuOpened() { visibility.menuOpened(); }
    void menuClosed() { visibility.menuClosed(); }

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

    void openPlayer() {
        if (prefs.getBoolean("startFull", false)) expand();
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
        if (enabled) visibility.enterFullScreen();
        else visibility.exitFullScreen();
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
        AlertDialog dialog = new AlertDialog.Builder(host).setTitle("View settings").setView(scroll)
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
                }).create();
        dialog.setOnDismissListener(ignored -> menuClosed());
        menuOpened();
        dialog.show();
    }
}
