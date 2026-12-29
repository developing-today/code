package today.developing.id.launchpad;

import android.app.Activity;
import android.content.Context;
import android.content.SharedPreferences;
import android.content.res.ColorStateList;
import android.content.res.Configuration;
import android.graphics.Typeface;
import android.graphics.drawable.ColorDrawable;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.os.Build;
import android.util.DisplayMetrics;
import android.util.TypedValue;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsetsController;
import android.webkit.WebView;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

import java.lang.ref.WeakReference;
import java.util.WeakHashMap;

import today.developing.id.launchpad.AppearanceChoice.Palette;
import today.developing.id.launchpad.AppearanceChoice.Role;

/** UI-thread mirror of the hosted appearance editor. No JS interface or shared account data. */
final class NativeAppearance {
    private static final int SYSTEM_BAR_MASK = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
            | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
    private static AppearanceChoice choice;
    private static long request, appliedRequest;
    private static WeakReference<Activity> visible = new WeakReference<>(null);
    private static WeakReference<WebView> installed = new WeakReference<>(null);
    private static final WeakHashMap<View, Original> ORIGINALS = new WeakHashMap<>();

    /** Immutable authored border stroke snapshot for GradientDrawable restoration. */
    static final class Stroke {
        final int widthPx;
        final int color;

        Stroke(int widthPx, int color) {
            this.widthPx = widthPx;
            this.color = color;
        }
    }

    private static final WeakHashMap<GradientDrawable, Stroke> ORIGINAL_STROKES = new WeakHashMap<>();

    /** Records an authored GradientDrawable border so DEFAULT reset restores it verbatim. */
    static void recordStroke(GradientDrawable drawable, int widthPx, int color) {
        if (drawable == null) return;
        if (widthPx > 0) {
            ORIGINAL_STROKES.put(drawable, new Stroke(widthPx, color));
        } else {
            ORIGINAL_STROKES.remove(drawable);
        }
    }

    static long beginReadTicket() {
        return ++request;
    }

    static boolean acceptReadTicket(long ticket) {
        if (ticket < appliedRequest) return false;
        appliedRequest = ticket;
        return true;
    }

    static void markLocalSave() {
        appliedRequest = ++request;
    }

    static void resetTicketsForTest() {
        request = 0;
        appliedRequest = 0;
    }

    private NativeAppearance() {}

    private static SharedPreferences preferences(Context context) {
        return context.getSharedPreferences("appearance.v1", Context.MODE_PRIVATE);
    }

    private static AppearanceChoice current(Context context) {
        if (choice == null) {
            choice = AppearanceChoice.decode(preferences(context).getString(AppearanceChoice.KEY, null));
            if (choice == null) choice = AppearanceChoice.DEFAULT;
        }
        return choice;
    }

    /** Returns the currently active appearance choice for {@code context}, never {@code null}. */
    static AppearanceChoice getCurrent(Context context) {
        if (context == null) return choice != null ? choice : AppearanceChoice.DEFAULT;
        return current(context.getApplicationContext());
    }

    /** Persists a validated choice to {@code appearance.v1} and repaints the visible Activity live. */
    static void save(Context context, AppearanceChoice next) {
        if (context == null) return;
        markLocalSave();
        AppearanceChoice effective = next != null ? next : AppearanceChoice.DEFAULT;
        String canonical = effective.encode();
        choice = effective;
        preferences(context.getApplicationContext()).edit().putString(AppearanceChoice.KEY, canonical).apply();
        Activity host = visible.get();
        if (host != null && !host.isDestroyed() && !host.isFinishing()) {
            apply(host);
            WebView player = installed.get();
            if (host instanceof PlayerActivity && player != null && player.isAttachedToWindow()) {
                offline(player);
            }
        }
    }

    /** Pure predicate: paint views when a custom theme is active OR when resetting a previously painted view to DEFAULT. */
    static boolean shouldPaint(AppearanceChoice active, boolean previouslyPainted) {
        AppearanceChoice effective = active != null ? active : AppearanceChoice.DEFAULT;
        return !effective.isDefault() || previouslyPainted;
    }

    /** Pure style-state model mirroring {@link Original} so theme-reset transitions are JVM-testable. */
    static final class StyleState {
        final float originalSp;
        final Role role;
        final boolean isEditText;
        final Palette base;
        final int originalStrokeWidth, originalStrokeColor;
        int originalFill, originalForeground;
        int appliedFill, appliedForeground;
        int strokeWidth;
        int strokeColor;
        float shadowRadius;
        float appliedSp;
        Palette lastColors;
        AppearanceChoice lastChoice;

        StyleState(Palette base, int originalFill, int originalForeground, float originalSp, Role role, boolean isEditText) {
            this(base, originalFill, originalForeground, 0, 0, originalSp, role, isEditText);
        }

        StyleState(Palette base, int originalFill, int originalForeground, int originalStrokeWidth,
                   int originalStrokeColor, float originalSp, Role role, boolean isEditText) {
            this.base = base;
            this.originalFill = originalFill;
            this.originalForeground = originalForeground;
            this.appliedFill = originalFill;
            this.appliedForeground = originalForeground;
            this.originalStrokeWidth = Math.max(0, originalStrokeWidth);
            this.originalStrokeColor = originalStrokeWidth > 0 ? originalStrokeColor : 0;
            this.strokeWidth = this.originalStrokeWidth;
            this.strokeColor = this.originalStrokeColor;
            this.originalSp = originalSp;
            this.appliedSp = originalSp;
            this.role = role;
            this.isEditText = isEditText;
        }

        /** Computes next fill, foreground, stroke, text size, and glow shadow for {@code targetChoice}. */
        boolean transition(AppearanceChoice targetChoice, Palette targetPalette, int currentFill, int currentForeground) {
            AppearanceChoice effective = targetChoice != null ? targetChoice : AppearanceChoice.DEFAULT;
            Palette p = targetPalette != null ? targetPalette : base;
            if (lastColors == p && lastChoice == effective
                    && currentFill == appliedFill && currentForeground == appliedForeground) {
                return false;
            }
            if (currentFill != appliedFill) originalFill = currentFill;
            if (currentForeground != appliedForeground) originalForeground = currentForeground;
            lastColors = p;
            lastChoice = effective;
            if (effective.isDefault()) {
                appliedFill = originalFill;
                appliedForeground = originalForeground;
                strokeWidth = originalStrokeWidth;
                strokeColor = originalStrokeColor;
                appliedSp = originalSp;
                shadowRadius = 0f;
            } else {
                appliedFill = remapFill(originalFill, base, p);
                appliedForeground = remapForeground(originalForeground, isEditText, role, base, p);
                if (p == base) {
                    strokeWidth = originalStrokeWidth;
                    strokeColor = originalStrokeColor;
                } else {
                    strokeWidth = originalFill == base.accent ? 0 : 1;
                    strokeColor = originalFill == base.raised ? p.accent : p.border;
                }
                appliedSp = effective.scaleSp(originalSp, role);
                shadowRadius = (role != Role.BODY && p.terminal) ? 5f : 0f;
            }
            return true;
        }
    }

    // Verify the document again in the renderer in case a navigation won the race.
    static void read(WebView web) {
        if (web == null || !HostedLinks.page(web.getUrl()) || HostedLinks.handoff(web.getUrl())) return;
        Context context = web.getContext().getApplicationContext();
        long ticket = beginReadTicket();
        web.evaluateJavascript("(() => {try {"
                + "if(location.origin !== '" + Catalog.ORIGIN + "' || !location.pathname.startsWith('/try/')) return null;"
                + "const value = localStorage.getItem('" + AppearanceChoice.KEY + "');"
                + "return value && value.length <= " + AppearanceChoice.LIMIT + " ? JSON.parse(value) : null;"
                + "} catch(e) {return null;}})()", value -> {
            AppearanceChoice next = AppearanceChoice.decode(value);
            if (next == null || !acceptReadTicket(ticket)) return;
            String canonical = next.encode();
            if (canonical.equals(current(context).encode())) return;
            choice = next;
            preferences(context).edit().putString(AppearanceChoice.KEY, canonical).apply();
            // onPause's asynchronous reply can arrive after the previous activity resumed.
            Activity host = visible.get();
            if (host != null && !host.isDestroyed() && !host.isFinishing()) {
                apply(host);
                WebView player = installed.get();
                if (host instanceof PlayerActivity && player != null && player.isAttachedToWindow())
                    offline(player);
            }
        });
    }

    // A one-way fallback for APK assets. The module respects explicit local preferences.
    static void offline(WebView web) {
        if (web == null || web.getUrl() == null || !web.getUrl().startsWith(OfflineAssets.ROOT + "?app=")) return;
        installed = new WeakReference<>(web);
        String settings = current(web.getContext()).encode();
        web.evaluateJavascript("if(location.origin + location.pathname === '" + OfflineAssets.ROOT + "') {"
                + "void import('/try/community/appearance.mjs').then(m => m.applyNativeAppearance("
                + settings + ")).catch(() => {});}", null);
    }

    static Palette resolvePalette(AppearanceChoice value, int uiMode) {
        AppearanceChoice effective = value != null ? value : AppearanceChoice.DEFAULT;
        int night = uiMode & Configuration.UI_MODE_NIGHT_MASK;
        return effective.palette(night == Configuration.UI_MODE_NIGHT_YES);
    }

    static int systemBarAppearance(Palette colors) {
        return colors != null && colors.light ? SYSTEM_BAR_MASK : 0;
    }

    private static Palette palette(Activity host) {
        return resolvePalette(current(host), host.getResources().getConfiguration().uiMode);
    }

    static int link(Activity host) {
        if (host == null) return AppearanceChoice.DEFAULT.palette(true).link;
        return palette(host).link;
    }

    /** Classifies a native text view into its appearance typography role. */
    static Role classifyRole(boolean isButton, boolean isEditText, boolean isBold, boolean selectable, float sp) {
        boolean label = !(isButton || isEditText);
        if (label && isBold) return Role.TITLE;
        if (label && (selectable || sp <= 12.5f)) return Role.CODE;
        return Role.BODY;
    }

    /** Remaps an authored base-palette surface color into the target palette. */
    static int remapFill(int fill, Palette base, Palette target) {
        if (base == null || target == null) return fill;
        if (fill == base.background) return target.background;
        if (fill == base.raised) return target.raised;
        if (fill == base.panel) return target.panel;
        if (fill == base.accent) return target.accent;
        return fill;
    }

    /** Remaps an authored base-palette foreground color into the target palette. */
    static int remapForeground(int foreground, boolean isEditText, Role role, Palette base, Palette target) {
        if (base == null || target == null) return foreground;
        if (foreground == base.background) return target.onAccent;
        if (foreground == base.muted) return target.muted;
        if (foreground == base.link) return target.link;
        if (foreground == base.accent) return role == Role.CODE && target.terminal ? target.warm : target.accent;
        if (foreground == base.text || isEditText) return target.text;
        return foreground;
    }

    static void apply(Activity host) {
        if (host == null) return;
        visible = new WeakReference<>(host);
        Palette colors = palette(host);
        View content = host.findViewById(android.R.id.content);
        paint(content, colors);
        // On Android 15 the app background extends under the system bars.
        if (content != null) content.post(() -> {
            if (Build.VERSION.SDK_INT < 35) return;
            WindowInsetsController bars = content.getWindowInsetsController();
            if (bars != null) bars.setSystemBarsAppearance(systemBarAppearance(colors), SYSTEM_BAR_MASK);
        });
    }

    static void applyRow(Activity host, View row) {
        if (host == null || row == null) return;
        paint(row, palette(host));
    }

    private static void paint(View view, Palette colors) {
        if (view == null || view instanceof WebView) return;
        TextView text = view instanceof TextView ? (TextView)view : null;
        // Leave system widgets, the Google button, and browser content untouched.
        if (text != null || ((view instanceof LinearLayout || view instanceof ScrollView)
                && view.getBackground() != null)) {
            Original original = ORIGINALS.get(view);
            if (shouldPaint(choice, original != null)) {
                Drawable background = view.getBackground();
                if (background instanceof RippleDrawable && ((RippleDrawable)background).getNumberOfLayers() > 0)
                    background = ((RippleDrawable)background).getDrawable(0);
                if (original == null) {
                    original = new Original(text);
                    ORIGINALS.put(view, original);
                }
                original.apply(view, background, text, colors);
            }
        }
        if (view instanceof ViewGroup) {
            ViewGroup group = (ViewGroup)view;
            for (int i = 0; i < group.getChildCount(); i++) paint(group.getChildAt(i), colors);
        }
    }

    private static Typeface face(String key, int style) {
        if (key == null) return Typeface.defaultFromStyle(style);
        switch (key) {
            case "terminal": case "mono": return Typeface.create(Typeface.MONOSPACE, style);
            case "book": case "serif": return Typeface.create(Typeface.SERIF, style);
            case "rounded": return Typeface.create("casual", style);
            case "condensed": return Typeface.create("sans-serif-condensed", style);
            case "humanist": return Typeface.create("sans-serif-medium", style);
            case "sans": return Typeface.create(Typeface.SANS_SERIF, style);
            default: return Typeface.defaultFromStyle(style);
        }
    }

    // A recycled row may have a new accent or selection state. Track the authored roles
    // separately from the applied colors, and always scale from the original size in sp.
    private static final class Original {
        private static final Palette BASE = AppearanceChoice.DEFAULT.palette(true);
        private float sp;
        private Typeface typeface;
        private Role role;
        private int foreground, fill, appliedForeground, appliedFill;
        private Palette lastColors;
        private AppearanceChoice lastChoice;

        @SuppressWarnings("deprecation")
        Original(TextView text) {
            if (text == null) return;
            DisplayMetrics metrics = text.getResources().getDisplayMetrics();
            sp = Build.VERSION.SDK_INT >= 34
                    ? TypedValue.deriveDimension(TypedValue.COMPLEX_UNIT_SP, text.getTextSize(), metrics)
                    : (metrics.scaledDensity > 0f ? text.getTextSize() / metrics.scaledDensity : text.getTextSize());
            typeface = text.getTypeface();
            foreground = text.getCurrentTextColor();
            role = classifyRole(
                    text instanceof Button,
                    text instanceof EditText,
                    typeface != null && typeface.isBold(),
                    text.isTextSelectable(),
                    sp);
        }

        void apply(View view, Drawable background, TextView text, Palette p) {
            GradientDrawable card = background instanceof GradientDrawable ? (GradientDrawable)background : null;
            ColorStateList tint = card == null ? null : card.getColor();
            int current = background instanceof ColorDrawable ? ((ColorDrawable)background).getColor()
                    : tint == null ? 0 : tint.getDefaultColor();
            int ink = text == null ? 0 : text.getCurrentTextColor();
            if (lastColors == p && lastChoice == choice && current == appliedFill && ink == appliedForeground)
                return;
            if (current != appliedFill) fill = current;
            if (ink != appliedForeground) foreground = ink;
            lastColors = p;
            lastChoice = choice;
            boolean resetToDefault = choice.isDefault();
            appliedFill = resetToDefault ? fill : remapFill(fill, BASE, p);
            float density = view.getResources().getDisplayMetrics().density;
            if (card != null && (fill == BASE.panel || fill == BASE.raised || fill == BASE.accent
                    || fill == BASE.background)) {
                card.setColor(appliedFill);
                Stroke authored = ORIGINAL_STROKES.get(card);
                if (resetToDefault || p == BASE) {
                    int authoredWidth = authored != null ? authored.widthPx : 0;
                    int authoredColor = authored != null ? authored.color : 0;
                    card.setStroke(authoredWidth, authoredColor);
                } else {
                    int stroke = fill == BASE.accent ? 0 : Math.max(1, Math.round(density));
                    card.setStroke(stroke, fill == BASE.raised ? p.accent : p.border);
                }
                if (view.getBackground() instanceof RippleDrawable) {
                    Palette ripplePalette = resetToDefault ? BASE : p;
                    ((RippleDrawable)view.getBackground()).setColor(ColorStateList.valueOf(
                            (ripplePalette.accent & 0x00ffffff) | 0x40000000));
                }
            } else if (background instanceof ColorDrawable && appliedFill != current) {
                ((ColorDrawable)background).setColor(appliedFill);
            }
            if (text == null) return;
            appliedForeground = resetToDefault ? foreground
                    : remapForeground(foreground, text instanceof EditText, role, BASE, p);
            text.setTextColor(appliedForeground);
            if (text instanceof EditText) text.setHintTextColor(resetToDefault ? BASE.muted : p.muted);
            String selected = resetToDefault ? "theme" : choice.font(role, p);
            int style = typeface == null ? Typeface.NORMAL : typeface.getStyle();
            text.setTypeface("theme".equals(selected) ? typeface : face(selected, style));
            float size = resetToDefault ? sp : choice.scaleSp(sp, role);
            // Fixed-width toolbar actions can wrap to two lines on compact phones.
            if (!resetToDefault && text instanceof Button && view.getBackground() instanceof RippleDrawable && size > 13f) {
                text.setAutoSizeTextTypeUniformWithConfiguration(13, Math.max(14, Math.round(size)),
                        1, TypedValue.COMPLEX_UNIT_SP);
            } else {
                if (text.getAutoSizeTextType() != TextView.AUTO_SIZE_TEXT_TYPE_NONE)
                    text.setAutoSizeTextTypeWithDefaults(TextView.AUTO_SIZE_TEXT_TYPE_NONE);
                text.setTextSize(TypedValue.COMPLEX_UNIT_SP, size);
            }
            if (role != Role.BODY) {
                int glow = ((role == Role.TITLE ? p.link : appliedForeground) & 0x00ffffff) | 0x77000000;
                text.setShadowLayer(!resetToDefault && p.terminal ? 5 * density : 0, 0, 0, glow);
            }
        }
    }
}
