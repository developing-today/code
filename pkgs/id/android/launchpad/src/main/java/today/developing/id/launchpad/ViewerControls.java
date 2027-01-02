package today.developing.id.launchpad;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.SharedPreferences;
import android.graphics.drawable.GradientDrawable;
import android.os.Build;
import android.view.DisplayCutout;
import android.view.Gravity;
import android.view.View;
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

import org.json.JSONException;
import org.json.JSONObject;

import java.util.Objects;

/** Shared online and installed viewer controls. The page gets no native JS interface. */
final class ViewerControls {
    static final String PREFS_NAME = "viewer.v1";
    static final String DIRECT_TERMINAL_OPT_IN_KEY = "directTerminalOptIn";
    static final String LAYOUT_SCHEMA = "id.ui-layout.v1";
    static final String DOCK_TOP = "top";
    static final String DOCK_BOTTOM = "bottom";
    static final int MIN_CONTROL_SCALE = 75;
    static final int MAX_CONTROL_SCALE = 150;
    static final int DEFAULT_CONTROL_SCALE = 100;
    static final int CONTROL_SCALE_STEP = 5;
    static final int CONTROL_SCALE_MAX_PROGRESS = (MAX_CONTROL_SCALE - MIN_CONTROL_SCALE) / CONTROL_SCALE_STEP;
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
    private boolean beforeCustom;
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
        baseLeft = root.getPaddingLeft();
        baseTop = root.getPaddingTop();
        baseRight = root.getPaddingRight();
        baseBottom = root.getPaddingBottom();
        prefs = host.getSharedPreferences(PREFS_NAME, Activity.MODE_PRIVATE);
        // No WebView touch listener. A game tap must never resize its surface.
        configureEdgeToEdge();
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

    /** Normalizes control dock position for id.ui-layout.v1 ("top" or "bottom"). */
    static String normalizeControlDock(String dock) {
        return DOCK_TOP.equals(dock) ? DOCK_TOP : DOCK_BOTTOM;
    }

    /** Clamps persisted controlScale values to the supported [75%, 150%] range. */
    static int clampControlScale(int scale) {
        return Math.max(MIN_CONTROL_SCALE, Math.min(MAX_CONTROL_SCALE, scale));
    }

    /** Converts a persisted controlScale percentage into a clamped SeekBar progress step. */
    static int controlScaleProgress(int scale) {
        return (clampControlScale(scale) - MIN_CONTROL_SCALE) / CONTROL_SCALE_STEP;
    }

    /** Converts a SeekBar progress step into a clamped controlScale percentage. */
    static int progressToControlScale(int progress) {
        int clamped = Math.max(0, Math.min(CONTROL_SCALE_MAX_PROGRESS, progress));
        return MIN_CONTROL_SCALE + clamped * CONTROL_SCALE_STEP;
    }

    /** Shared layout preferences aligned with web id.ui-layout.v1 while preserving per-app custom buttons. */
    static final class LayoutPrefs {
        final boolean sidebarOpen;
        final String controlDock;
        final int controlScale;
        final boolean leftHanded;
        final boolean compactMode;

        LayoutPrefs(boolean sidebarOpen, String controlDock, int controlScale,
                    boolean leftHanded, boolean compactMode) {
            this.sidebarOpen = sidebarOpen;
            this.controlDock = normalizeControlDock(controlDock);
            this.controlScale = clampControlScale(controlScale);
            this.leftHanded = leftHanded;
            this.compactMode = compactMode;
        }

        static LayoutPrefs load(SharedPreferences prefs) {
            if (prefs == null) {
                return new LayoutPrefs(true, DOCK_BOTTOM, DEFAULT_CONTROL_SCALE, false, false);
            }
            return new LayoutPrefs(
                    prefs.getBoolean("sidebarOpen", true),
                    prefs.getString("controlDock", DOCK_BOTTOM),
                    prefs.getInt("controlScale", DEFAULT_CONTROL_SCALE),
                    prefs.getBoolean("leftHanded", false),
                    prefs.getBoolean("compactMode", false)
            );
        }

        void save(SharedPreferences prefs) {
            if (prefs == null) return;
            prefs.edit()
                    .putString("layoutSchema", LAYOUT_SCHEMA)
                    .putBoolean("sidebarOpen", sidebarOpen)
                    .putString("controlDock", controlDock)
                    .putInt("controlScale", controlScale)
                    .putBoolean("leftHanded", leftHanded)
                    .putBoolean("compactMode", compactMode)
                    .apply();
        }

        /** Serializes to the web id.ui-layout.v1 JSON schema. */
        String toWebJson() {
            try {
                return new JSONObject()
                        .put("version", 1)
                        .put("sidebarCollapsed", !sidebarOpen)
                        .put("controlDock", controlDock)
                        .put("controlScale", controlScale / 100.0)
                        .put("leftHanded", leftHanded)
                        .put("compactMode", compactMode)
                        .toString();
            } catch (JSONException impossible) {
                throw new AssertionError(impossible);
            }
        }

        @Override public boolean equals(Object other) {
            if (this == other) return true;
            if (!(other instanceof LayoutPrefs)) return false;
            LayoutPrefs that = (LayoutPrefs) other;
            return sidebarOpen == that.sidebarOpen
                    && controlScale == that.controlScale
                    && leftHanded == that.leftHanded
                    && compactMode == that.compactMode
                    && controlDock.equals(that.controlDock);
        }

        @Override public int hashCode() {
            return Objects.hash(sidebarOpen, controlDock, controlScale, leftHanded, compactMode);
        }

        @Override public String toString() {
            return "LayoutPrefs{sidebarOpen=" + sidebarOpen + ", controlDock=" + controlDock
                    + ", controlScale=" + controlScale + ", leftHanded=" + leftHanded
                    + ", compactMode=" + compactMode + "}";
        }
    }

    /** Returns the target child index for the toolbar inside root ("top" -> 0, "bottom" -> last). */
    static int toolbarIndex(String controlDock, int childCount) {
        if (DOCK_TOP.equals(normalizeControlDock(controlDock))) return 0;
        return Math.max(0, childCount - 1);
    }

    /** Computes toolbar button text size in sp for a clamped controlScale percentage. */
    static float scaledButtonTextSizeSp(int controlScale) {
        return 13f * clampControlScale(controlScale) / 100f;
    }

    /** Computes toolbar button minimum height in dp for controlScale and compactMode. */
    static int scaledButtonMinHeightDp(int controlScale, boolean compactMode) {
        int base = compactMode ? 36 : 48;
        return Math.max(28, Math.round(base * clampControlScale(controlScale) / 100f));
    }

    /** Computes toolbar button vertical padding in dp for compactMode. */
    static int buttonVerticalPaddingDp(boolean compactMode) {
        return compactMode ? 1 : 3;
    }

    /** Computes toolbar container vertical padding in dp for compactMode. */
    static int toolbarVerticalPaddingDp(boolean compactMode) {
        return compactMode ? 0 : 2;
    }

    /** Computes View layout direction for leftHanded mode. */
    static int toolbarLayoutDirection(boolean leftHanded) {
        return leftHanded ? View.LAYOUT_DIRECTION_RTL : View.LAYOUT_DIRECTION_LTR;
    }

    /** Builds a safe JS snippet that merges LayoutPrefs into web localStorage id.ui-layout.v1. */
    static String layoutSyncScript(LayoutPrefs layout) {
        LayoutPrefs effective = layout != null
                ? layout : new LayoutPrefs(true, DOCK_BOTTOM, DEFAULT_CONTROL_SCALE, false, false);
        return "(function(){try{"
                + "var key='" + LAYOUT_SCHEMA + "';"
                + "var patch=" + effective.toWebJson() + ";"
                + "var prev={};"
                + "try{var raw=localStorage.getItem(key);if(raw){var parsed=JSON.parse(raw);"
                + "if(parsed&&typeof parsed==='object'&&!Array.isArray(parsed))prev=parsed;}}catch(e){}"
                + "var next=Object.assign({},prev,patch);"
                + "localStorage.setItem(key,JSON.stringify(next));"
                + "window.dispatchEvent(new CustomEvent('id-layout-prefs',{detail:next}));"
                + "}catch(e){}})();";
    }

    /** Returns whether the user has explicitly opted in to Direct Terminal permission requests. */
    static boolean isDirectTerminalOptIn(SharedPreferences prefs) {
        return prefs != null && prefs.getBoolean(DIRECT_TERMINAL_OPT_IN_KEY, false);
    }

    /** Persists the Direct Terminal opt-in preference. */
    static void setDirectTerminalOptIn(SharedPreferences prefs, boolean enabled) {
        if (prefs == null) return;
        prefs.edit().putBoolean(DIRECT_TERMINAL_OPT_IN_KEY, enabled).apply();
    }

    /**
     * Persists the Direct Terminal opt-in only when the parent settings dialog is saved.
     * Cancelling the dialog must leave {@code prefs} untouched.
     */
    static boolean applyDirectTerminalSettingsSave(
            SharedPreferences prefs,
            boolean saveClicked,
            boolean checked,
            boolean confirmed
    ) {
        if (!saveClicked) return isDirectTerminalOptIn(prefs);
        boolean next = checked && confirmed;
        setDirectTerminalOptIn(prefs, next);
        return next;
    }

    /**
     * Shows the mandatory warning confirmation dialog before enabling Direct Terminal opt-in.
     * Does NOT mutate {@code prefs}; callers decide when to persist (immediately in Launchpad
     * Settings or only on Save in {@link #settings()}).
     */
    static void showDirectTerminalConfirmDialog(
            Activity host,
            SharedPreferences prefs,
            Runnable onEnabled,
            Runnable onCancelled
    ) {
        if (host == null || host.isFinishing() || host.isDestroyed()) {
            if (onCancelled != null) onCancelled.run();
            return;
        }
        new AlertDialog.Builder(host)
                .setTitle("Allow Direct Terminal requests?")
                .setMessage(PermissionSheet.terminalWarning("terminal.direct"))
                .setPositiveButton("Allow requests", (d, w) -> {
                    if (onEnabled != null) onEnabled.run();
                })
                .setNegativeButton("Cancel", (d, w) -> {
                    if (onCancelled != null) onCancelled.run();
                })
                .setOnCancelListener(d -> {
                    if (onCancelled != null) onCancelled.run();
                })
                .show();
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
        // Insets are handled explicitly by the root, including IME in immersive mode.
        if (Build.VERSION.SDK_INT >= 30) window.setDecorFitsSystemWindows(false);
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

    /** Apply the initial immersive state without the expand() toast:
     * recreation must be silent, and a saved windowed state must not expand. */
    void restoreInitial(Boolean saved) {
        setFull(initialFull(saved, prefs.getBoolean("startFull", ViewerControlsVisibility.START_FULL)));
    }

    void navigated(String previous, String next) {
        if (custom == null && ViewerControlsVisibility.newPage(previous, next)) restoreInitial(null);
    }

    void focusChanged(boolean focused) {
        // The keyboard, file picker and account sheet can all restore the system bars.
        if (focused && full && root.isAttachedToWindow()) bars();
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
        beforeCustom = full;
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
        setFull(beforeCustom);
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

    /** Un-fullscreens the viewer before presenting a Launchpad system prompt (e.g. terminal.direct). */
    void exitForSystemPrompt() {
        if (custom != null) {
            WebChromeClient.CustomViewCallback done = callback;
            hideCustom();
            if (done != null) done.onCustomViewHidden();
        }
        setFull(false);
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
        toolbar.setVisibility(enabled ? View.GONE : View.VISIBLE);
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
                    ? View.SYSTEM_UI_FLAG_LAYOUT_STABLE | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                      | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                      | View.SYSTEM_UI_FLAG_FULLSCREEN | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                      | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY : originalUi);
        }
        root.requestApplyInsets();
    }

    void syncLayoutToWeb() {
        if (web == null) return;
        LayoutPrefs layout = LayoutPrefs.load(prefs);
        try {
            web.evaluateJavascript(layoutSyncScript(layout), null);
        } catch (RuntimeException ignored) {
            // WebView may be torn down or not yet ready.
        }
    }

    private void apply() {
        int zoom = textZoom(originalZoom, prefs.getInt("textScale", 100));
        if (zoom != web.getSettings().getTextZoom()) web.getSettings().setTextZoom(zoom);
        root.setKeepScreenOn(full && prefs.getBoolean("keepAwake", false));
        LayoutPrefs layout = LayoutPrefs.load(prefs);
        int currentIndex = root.indexOfChild(toolbar);
        int childCount = root.getChildCount();
        if (currentIndex >= 0 && childCount > 1) {
            int targetIndex = toolbarIndex(layout.controlDock, childCount);
            if (currentIndex != targetIndex) {
                android.view.ViewGroup.LayoutParams lp = toolbar.getLayoutParams();
                root.removeView(toolbar);
                int clamped = Math.max(0, Math.min(targetIndex, root.getChildCount()));
                if (lp != null) root.addView(toolbar, clamped, lp);
                else root.addView(toolbar, clamped);
            }
        }
        toolbar.setLayoutDirection(toolbarLayoutDirection(layout.leftHanded));
        int barPadV = dp(toolbar, toolbarVerticalPaddingDp(layout.compactMode));
        toolbar.setPadding(toolbar.getPaddingLeft(), barPadV, toolbar.getPaddingRight(), barPadV);
        float textSizeSp = scaledButtonTextSizeSp(layout.controlScale);
        int minHeightPx = dp(toolbar, scaledButtonMinHeightDp(layout.controlScale, layout.compactMode));
        int btnPadV = dp(toolbar, buttonVerticalPaddingDp(layout.compactMode));
        for (int i = 0; i < toolbar.getChildCount(); i++) {
            View child = toolbar.getChildAt(i);
            if (child instanceof Button) {
                Button btn = (Button) child;
                btn.setTextSize(textSizeSp);
                btn.setMinHeight(minHeightPx);
                btn.setMinimumHeight(minHeightPx);
                btn.setPadding(btn.getPaddingLeft(), btnPadV, btn.getPaddingRight(), btnPadV);
            }
        }
        syncLayoutToWeb();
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
        start.setText("Open apps in full screen");
        start.setChecked(prefs.getBoolean("startFull", ViewerControlsVisibility.START_FULL));
        content.addView(start);
        CheckBox awake = new CheckBox(host);
        awake.setText("Keep screen awake in full screen");
        awake.setChecked(prefs.getBoolean("keepAwake", false));
        content.addView(awake);
        LayoutPrefs layout = LayoutPrefs.load(prefs);
        CheckBox dockTop = new CheckBox(host);
        dockTop.setText("Dock control bar at top");
        dockTop.setChecked(DOCK_TOP.equals(layout.controlDock));
        content.addView(dockTop);
        TextView controlLabel = new TextView(host);
        controlLabel.setGravity(Gravity.CENTER);
        controlLabel.setPadding(0, dp(root, 8), 0, 0);
        controlLabel.setTextSize(14);
        content.addView(controlLabel);
        SeekBar controlSize = new SeekBar(host);
        controlSize.setContentDescription("Control bar scale");
        controlSize.setMax(CONTROL_SCALE_MAX_PROGRESS);
        controlSize.setProgress(controlScaleProgress(layout.controlScale));
        controlLabel.setText("Control scale · " + progressToControlScale(controlSize.getProgress()) + "%");
        controlSize.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            @Override public void onProgressChanged(SeekBar slider, int value, boolean byUser) {
                controlLabel.setText("Control scale · " + progressToControlScale(value) + "%");
            }
            @Override public void onStartTrackingTouch(SeekBar slider) {}
            @Override public void onStopTrackingTouch(SeekBar slider) {}
        });
        content.addView(controlSize, new LinearLayout.LayoutParams(-1, dp(root, 44)));
        CheckBox leftHanded = new CheckBox(host);
        leftHanded.setText("Left-handed control layout");
        leftHanded.setChecked(layout.leftHanded);
        content.addView(leftHanded);
        CheckBox compactMode = new CheckBox(host);
        compactMode.setText("Compact toolbar mode");
        compactMode.setChecked(layout.compactMode);
        content.addView(compactMode);
        CheckBox sidebarOpen = new CheckBox(host);
        sidebarOpen.setText("Keep sidebar open when supported");
        sidebarOpen.setChecked(layout.sidebarOpen);
        content.addView(sidebarOpen);
        CheckBox directTerminal = new CheckBox(host);
        directTerminal.setText("Allow apps to request Direct Terminal access");
        directTerminal.setChecked(isDirectTerminalOptIn(prefs));
        final boolean[] directConfirmed = {isDirectTerminalOptIn(prefs)};
        directTerminal.setOnClickListener(v -> {
            if (directTerminal.isChecked()) {
                directTerminal.setChecked(false);
                showDirectTerminalConfirmDialog(host, prefs,
                        () -> {
                            directConfirmed[0] = true;
                            directTerminal.setChecked(true);
                        },
                        () -> {
                            directConfirmed[0] = false;
                            directTerminal.setChecked(false);
                        });
            } else {
                directConfirmed[0] = false;
            }
        });
        content.addView(directTerminal);
        TextView hint = new TextView(host);
        hint.setPadding(0, dp(root, 10), 0, 0);
        hint.setText("Applies to Live and Offline views on this device (schema: " + LAYOUT_SCHEMA
                + "). Per-app custom buttons are preserved. Use Android Back to exit full screen.");
        content.addView(hint);
        AlertDialog settingsDialog = new AlertDialog.Builder(host).setTitle("View settings").setView(scroll)
                .setNeutralButton("Reset", (dialog, which) -> {
                    prefs.edit().remove("textScale").remove("startFull").remove("keepAwake")
                            .remove("layoutSchema").remove("sidebarOpen").remove("controlDock")
                            .remove("controlScale").remove("leftHanded").remove("compactMode")
                            .remove(DIRECT_TERMINAL_OPT_IN_KEY).apply();
                    apply();
                    restoreInitial(null);
                })
                .setNegativeButton("Cancel", null)
                .setPositiveButton("Save", (dialog, which) -> {
                    prefs.edit().putInt("textScale", progressToTextScale(size.getProgress()))
                            .putBoolean("startFull", start.isChecked())
                            .putBoolean("keepAwake", awake.isChecked()).apply();
                    new LayoutPrefs(
                            sidebarOpen.isChecked(),
                            dockTop.isChecked() ? DOCK_TOP : DOCK_BOTTOM,
                            progressToControlScale(controlSize.getProgress()),
                            leftHanded.isChecked(),
                            compactMode.isChecked()
                    ).save(prefs);
                    applyDirectTerminalSettingsSave(prefs, true, directTerminal.isChecked(), directConfirmed[0]);
                    apply();
                    restoreInitial(null);
                }).create();
        settingsDialog.show();
    }

    void audioSettings(AudioBridge bridge, LaunchpadAudio audio) {
        AlertDialog dialog = createAudioDialog(host, root, bridge, audio, null);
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

        return new AlertDialog.Builder(host).setTitle("Sound & music").setView(scroll)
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
