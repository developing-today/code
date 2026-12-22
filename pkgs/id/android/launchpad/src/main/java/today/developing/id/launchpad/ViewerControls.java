package today.developing.id.launchpad;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.SharedPreferences;
import android.graphics.drawable.GradientDrawable;
import android.os.Build;
import android.view.DisplayCutout;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewConfiguration;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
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
    static final int DARK_SURFACE = 0xff101922;
    static final int MIN_TEXT_SCALE = 85;
    static final int MAX_TEXT_SCALE = 150;
    static final int DEFAULT_TEXT_SCALE = 100;
    static final int TEXT_SCALE_STEP = 5;
    static final int TEXT_SCALE_MAX_PROGRESS = (MAX_TEXT_SCALE - MIN_TEXT_SCALE) / TEXT_SCALE_STEP;
    private static final int LIGHT_BAR_CONTROLLER_MASK =
            WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                    | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;

    private final Activity host;
    private final LinearLayout root, toolbar;
    private final SharedPreferences prefs;
    private final WebView web;
    private final int originalZoom;
    private final ViewerControlsVisibility visibility;
    private final int touchSlop;
    private float touchDownX, touchDownY;
    private final int baseLeft, baseTop, baseRight, baseBottom;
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
        baseLeft = root.getPaddingLeft();
        baseTop = root.getPaddingTop();
        baseRight = root.getPaddingRight();
        baseBottom = root.getPaddingBottom();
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
        configureEdgeToEdge();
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

    /** A recreated activity's saved flag wins over the start-full preference;
     * with no saved state the preference decides. Pure, so tests can pin it. */
    static boolean initialFull(Boolean saved, boolean startFull) {
        return saved != null ? saved : startFull;
    }

    /** Clamps persisted textScale values to the supported [85%, 150%] SeekBar range. */
    static int clampTextScale(int scale) {
        return Math.max(MIN_TEXT_SCALE, Math.min(MAX_TEXT_SCALE, scale));
    }

    /** Converts a persisted textScale percentage into a clamped SeekBar progress step. */
    static int textScaleProgress(int scale) {
        return (clampTextScale(scale) - MIN_TEXT_SCALE) / TEXT_SCALE_STEP;
    }

    /** Converts a SeekBar progress step into a clamped textScale percentage. */
    static int progressToTextScale(int progress) {
        int clamped = Math.max(0, Math.min(TEXT_SCALE_MAX_PROGRESS, progress));
        return MIN_TEXT_SCALE + clamped * TEXT_SCALE_STEP;
    }

    /** Computes a positive WebView textZoom from the baseline zoom and a clamped percentage scale. */
    static int textZoom(int originalZoom, int scale) {
        int base = Math.max(1, originalZoom);
        return Math.max(1, Math.round(base * clampTextScale(scale) / 100f));
    }

    /** Computes safe-area root padding from base padding and active insets.
     * In fullscreen mode callers pass only IME insets so content stays edge-to-edge. */
    static int[] safePadding(int left, int top, int right, int bottom,
                             int insetLeft, int insetTop, int insetRight, int insetBottom,
                             boolean full) {
        if (full) {
            return new int[]{left, top, right, bottom + Math.max(0, insetBottom)};
        }
        return new int[]{
                left + Math.max(0, insetLeft),
                top + Math.max(0, insetTop),
                right + Math.max(0, insetRight),
                bottom + Math.max(0, insetBottom)
        };
    }

    @SuppressWarnings("deprecation")
    private void configureEdgeToEdge() {
        configureSystemBars();
        root.setOnApplyWindowInsetsListener((view, windowInsets) -> {
            int insetLeft = 0, insetTop = 0, insetRight = 0, insetBottom = 0;
            if (Build.VERSION.SDK_INT >= 30) {
                android.graphics.Insets active = windowInsets.getInsets(full
                        ? WindowInsets.Type.ime()
                        : WindowInsets.Type.systemBars()
                                | WindowInsets.Type.displayCutout()
                                | WindowInsets.Type.ime());
                insetLeft = active.left;
                insetTop = active.top;
                insetRight = active.right;
                insetBottom = active.bottom;
            } else {
                insetLeft = windowInsets.getSystemWindowInsetLeft();
                insetTop = windowInsets.getSystemWindowInsetTop();
                insetRight = windowInsets.getSystemWindowInsetRight();
                insetBottom = windowInsets.getSystemWindowInsetBottom();
                if (!full && Build.VERSION.SDK_INT >= 28) {
                    DisplayCutout cutout = windowInsets.getDisplayCutout();
                    if (cutout != null) {
                        insetLeft = Math.max(insetLeft, cutout.getSafeInsetLeft());
                        insetTop = Math.max(insetTop, cutout.getSafeInsetTop());
                        insetRight = Math.max(insetRight, cutout.getSafeInsetRight());
                        insetBottom = Math.max(insetBottom, cutout.getSafeInsetBottom());
                    }
                }
            }
            int[] padding = safePadding(baseLeft, baseTop, baseRight, baseBottom,
                    insetLeft, insetTop, insetRight, insetBottom, full);
            view.setPadding(padding[0], padding[1], padding[2], padding[3]);
            return windowInsets;
        });
        root.requestApplyInsets();
    }

    @SuppressWarnings("deprecation")
    private void configureSystemBars() {
        Window window = host.getWindow();
        if (window == null) return;
        WindowManager.LayoutParams params = window.getAttributes();
        if (params != null) {
            if (Build.VERSION.SDK_INT >= 35) {
                if (params.layoutInDisplayCutoutMode != WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS) {
                    params.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS;
                    window.setAttributes(params);
                }
            } else if (Build.VERSION.SDK_INT >= 28) {
                if (params.layoutInDisplayCutoutMode != WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES) {
                    params.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
                    window.setAttributes(params);
                }
            }
        }
        if (Build.VERSION.SDK_INT < 35) {
            window.setStatusBarColor(DARK_SURFACE);
            window.setNavigationBarColor(DARK_SURFACE);
        }
        if (Build.VERSION.SDK_INT >= 29) {
            window.setNavigationBarContrastEnforced(false);
        }
        if (Build.VERSION.SDK_INT >= 30) {
            WindowInsetsController controller = window.getInsetsController();
            if (controller != null) {
                controller.setSystemBarsAppearance(0, LIGHT_BAR_CONTROLLER_MASK);
            }
        } else {
            View decor = window.getDecorView();
            int flags = decor.getSystemUiVisibility();
            int cleared = flags & ~(View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR
                    | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR);
            if (cleared != flags) decor.setSystemUiVisibility(cleared);
        }
    }

    /** Registers a predictive-back callback on API 33+; returns an opaque token to unregister. */
    static Object registerBackCallback(Activity host, Runnable action) {
        if (host == null || action == null) return null;
        if (Build.VERSION.SDK_INT >= 33) {
            return BackCompat.register(host, action);
        }
        return null;
    }

    /** Unregisters a previously registered predictive-back callback on API 33+. */
    static void unregisterBackCallback(Activity host, Object token) {
        if (host == null || token == null) return;
        if (Build.VERSION.SDK_INT >= 33) {
            BackCompat.unregister(host, token);
        }
    }

    private static final class BackCompat {
        private BackCompat() {}

        static Object register(Activity host, Runnable action) {
            android.window.OnBackInvokedCallback callback = action::run;
            host.getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                    android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT, callback);
            return callback;
        }

        static void unregister(Activity host, Object token) {
            if (token instanceof android.window.OnBackInvokedCallback) {
                host.getOnBackInvokedDispatcher().unregisterOnBackInvokedCallback(
                        (android.window.OnBackInvokedCallback) token);
            }
        }
    }

    boolean isFull() { return full; }
    boolean hasCustomView() { return custom != null; }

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
        if (view == null || custom != null || view.getParent() != null) {
            if (done != null) done.onCustomViewHidden();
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
            if (done != null) done.onCustomViewHidden();
        } else setFull(false);
        return true;
    }

    @SuppressWarnings("deprecation")
    private void setFull(boolean enabled) {
        if (enabled == full) return;
        if (enabled && Build.VERSION.SDK_INT < 30) {
            Window window = host.getWindow();
            if (window != null) {
                originalUi = window.getDecorView().getSystemUiVisibility();
            }
        }
        full = enabled;
        if (enabled) visibility.enterFullScreen();
        else visibility.exitFullScreen();
        root.setKeepScreenOn(full && prefs.getBoolean("keepAwake", false));
        if (root.isAttachedToWindow()) bars();
        else root.post(() -> { if (full == enabled) bars(); });
        root.requestApplyInsets();
    }

    void resume() {
        apply();
        if (full && root.isAttachedToWindow()) bars();
    }

    @SuppressWarnings("deprecation")
    private void bars() {
        Window window = host.getWindow();
        if (window == null) return;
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
        int zoom = textZoom(originalZoom, prefs.getInt("textScale", 100));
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
        size.setMax(TEXT_SCALE_MAX_PROGRESS);
        size.setProgress(textScaleProgress(prefs.getInt("textScale", DEFAULT_TEXT_SCALE)));
        label.setText("Text size · " + progressToTextScale(size.getProgress()) + "%");
        size.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            @Override public void onProgressChanged(SeekBar slider, int value, boolean byUser) {
                label.setText("Text size · " + progressToTextScale(value) + "%");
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
        AlertDialog settingsDialog = new AlertDialog.Builder(host).setTitle("View settings").setView(scroll)
                .setNeutralButton("Reset", (dialog, which) -> {
                    prefs.edit().remove("textScale").remove("startFull").remove("keepAwake").apply();
                    apply();
                })
                .setNegativeButton("Cancel", null)
                .setPositiveButton("Save", (dialog, which) -> {
                    prefs.edit().putInt("textScale", progressToTextScale(size.getProgress()))
                            .putBoolean("startFull", start.isChecked())
                            .putBoolean("keepAwake", awake.isChecked()).apply();
                    apply();
                }).create();
        settingsDialog.setOnDismissListener(ignored -> menuClosed());
        menuOpened();
        settingsDialog.show();
    }

    void audioSettings(AudioBridge bridge, LaunchpadAudio audio) {
        AlertDialog dialog = createAudioDialog(host, root, bridge, audio, null);
        dialog.setOnDismissListener(ignored -> menuClosed());
        menuOpened();
        dialog.show();
    }

    static void showAudioDialog(
            Activity host,
            View anchor,
            AudioBridge bridge,
            LaunchpadAudio audio,
            Runnable onChange
    ) {
        createAudioDialog(host, anchor, bridge, audio, onChange).show();
    }

    static AlertDialog createAudioDialog(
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
                }).create();
    }
}
