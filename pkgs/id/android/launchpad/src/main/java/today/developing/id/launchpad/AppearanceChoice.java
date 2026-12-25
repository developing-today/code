package today.developing.id.launchpad;

import org.json.JSONException;
import org.json.JSONObject;

import java.util.Collections;
import java.util.HashMap;
import java.util.Map;
import java.util.Objects;
import java.util.Set;

/** Only these bounded, non-identifying preferences can cross between the two WebView origins. */
final class AppearanceChoice {
    static final String KEY = "id.launchpad.appearance.v1";
    static final int LIMIT = 512;
    static final int MIN_SIZE = 14;
    static final int MAX_SIZE = 24;
    static final int MIN_TITLE_SCALE = 80;
    static final int MAX_TITLE_SCALE = 150;
    static final int MIN_CODE_SCALE = 80;
    static final int MAX_CODE_SCALE = 160;
    static final AppearanceChoice DEFAULT =
            new AppearanceChoice("app", "theme", "theme", "theme", 16, 100, 100);

    final String theme, body, title, code;
    final int size, titleScale, codeScale;

    private AppearanceChoice(String theme, String body, String title, String code,
                             int size, int titleScale, int codeScale) {
        this.theme = theme;
        this.body = body;
        this.title = title;
        this.code = code;
        this.size = size;
        this.titleScale = titleScale;
        this.codeScale = codeScale;
    }

    // Match community/appearance.mjs. "app" keeps the native launcher's own default colors.
    static final class Palette {
        final String body, title;
        final int background, panel, raised, border, text, muted, accent, link, warm, onAccent;
        final boolean terminal, light;

        Palette(String key, String body, String title, String hex) {
            this.body = body;
            this.title = title;
            String[] tokens = hex.split(" ");
            int[] colors = new int[tokens.length];
            for (int i = 0; i < colors.length; i++)
                colors[i] = 0xff000000 | Integer.parseInt(tokens[i], 16);
            background = colors[0];
            panel = colors[1];
            raised = colors[2];
            border = colors[3];
            text = colors[4];
            muted = colors[5];
            accent = colors[6];
            link = colors[7];
            warm = colors[8];
            onAccent = colors[10];
            terminal = "terminal".equals(body);
            light = "paper".equals(key) || "meadow".equals(key) || "sky".equals(key) || "ink".equals(key);
        }
    }

    private static final Map<String, Palette> PALETTES = new HashMap<>();

    private static void add(String key, String body, String title, String colors) {
        PALETTES.put(key, new Palette(key, body, title, colors));
    }

    static {
        add("app", "system", "system", "101922 1b2936 263849 40536a f2f6fa aec2d4 70e1c2 99caff ffd58a ffa694 101922");
        add("midnight", "system", "system", "0b111c 151e2c 1b293c 40536a edf4ff b6c5d9 80f1c6 91cfff ffd58a ffa694 09271e");
        add("oled", "terminal", "terminal", "000000 080b10 101921 295273 d6ecff 99b7cf 51ffab 59b8ff ffc05c ff9481 001e13");
        add("sneak", "terminal", "terminal", "000000 080a0d 121820 285676 d6ecff 97bfde 53b5ff 82ceff ffb963 ff9481 00162b");
        add("arch", "terminal", "terminal", "000000 060c08 101b13 245638 dbffe3 98c4a3 55f78b 87ffbf ffbe64 ff9589 031c0e");
        add("mech", "terminal", "terminal", "000000 0d0903 21180d 734622 ffe5c2 d9b58f ffad44 ffd186 ffdf64 ff9684 270e01");
        add("plum", "humanist", "rounded", "161023 241a36 302448 655088 f7edff c9bade dbb4ff 92daff ffcc89 ffa5ba 270d3a");
        add("tide", "sans", "humanist", "031c23 092e36 113943 396975 e0f9f7 aacfd1 6deddb 95dcff ffdb8b ffa99c 032527");
        add("ember", "system", "book", "241515 341f1d 442924 784e41 fff2db e1bfae ffad82 ffc888 f8db7e ffaaac 381606");
        add("rose", "rounded", "rounded", "25101d 371d2b 48253a 85516b fff1f7 ebc1d5 ffa7ce d4c0ff ffd9a0 ffb698 3d0925");
        add("paper", "serif", "book", "f6f0df fffbec efe6cf b9a98d 342816 604f39 774510 733626 813513 9c2029 fffbed");
        add("meadow", "humanist", "book", "edf5eb fbfff8 dfedde 9eb79e 11342d 405e50 005939 135344 733b07 982621 ffffff");
        add("sky", "system", "system", "f1f6ff ffffff e1ebfb a4b7d0 112641 425674 164d9a 134b9c 813500 9c2338 ffffff");
        add("ink", "sans", "sans", "ffffff ffffff ececec 414141 000000 333333 000000 002f93 723100 8c051c ffffff");
        add("contrast", "system", "system", "000000 000000 101010 e4e4e4 ffffff d8d8d8 ffff54 7ee9ff ffd765 ff9e96 000000");
    }

    /** Returns true when {@code theme} is {@code "auto"} or a known palette key. */
    static boolean isValidTheme(String theme) {
        return "auto".equals(theme) || (theme != null && PALETTES.containsKey(theme));
    }

    /** Returns true when {@code face} is an allowed appearance font-family key. */
    static boolean isValidFace(String face) {
        if (face == null) return false;
        switch (face) {
            case "theme": case "system": case "sans": case "serif": case "mono":
            case "rounded": case "humanist": case "book": case "terminal": case "condensed":
                return true;
            default:
                return false;
        }
    }

    /** Returns an unmodifiable view of all built-in palette names (excluding {@code "auto"}). */
    static Set<String> paletteNames() {
        return Collections.unmodifiableSet(PALETTES.keySet());
    }

    /** Resolves {@code "auto"} to {@code "midnight"} or {@code "sky"} based on dark mode. */
    String resolvedTheme(boolean dark) {
        return "auto".equals(theme) ? (dark ? "midnight" : "sky") : theme;
    }

    /** Returns true when this choice matches {@link #DEFAULT} across all fields. */
    boolean isDefault() {
        return equals(DEFAULT);
    }

    /** Decodes {@code raw} or returns {@link #DEFAULT} when missing or invalid. */
    static AppearanceChoice decodeOrDefault(String raw) {
        AppearanceChoice decoded = decode(raw);
        return decoded != null ? decoded : DEFAULT;
    }

    /** Returns true when the resolved palette for {@code dark} is a light theme. */
    boolean isLight(boolean dark) {
        Palette p = palette(dark);
        return p != null && p.light;
    }

    /** Returns true when the resolved palette for {@code dark} uses terminal styling. */
    boolean isTerminal(boolean dark) {
        Palette p = palette(dark);
        return p != null && p.terminal;
    }

    /** Returns true when any font face or size/scale differs from {@link #DEFAULT}. */
    boolean hasCustomTypography() {
        return !DEFAULT.body.equals(body)
                || !DEFAULT.title.equals(title)
                || !DEFAULT.code.equals(code)
                || size != DEFAULT.size
                || titleScale != DEFAULT.titleScale
                || codeScale != DEFAULT.codeScale;
    }

    Palette palette(boolean dark) {
        return PALETTES.get(resolvedTheme(dark));
    }

    /** Returns true when the resolved palette for {@code dark} is a light theme. */
    boolean isLightTheme(boolean dark) {
        Palette resolved = palette(dark);
        return resolved != null && resolved.light;
    }

    /** Returns true when the resolved palette for {@code dark} uses terminal typography. */
    boolean isTerminalTheme(boolean dark) {
        Palette resolved = palette(dark);
        return resolved != null && resolved.terminal;
    }

    private static int clamp(int value, int min, int max) {
        return Math.max(min, Math.min(max, value));
    }

    /** Return a copy with {@code nextTheme} if valid, or {@code this} if invalid/unchanged. */
    AppearanceChoice withTheme(String nextTheme) {
        if (!isValidTheme(nextTheme) || nextTheme.equals(theme)) return this;
        return new AppearanceChoice(nextTheme, body, title, code, size, titleScale, codeScale);
    }

    /** Return a copy with base font size clamped to [{@link #MIN_SIZE}, {@link #MAX_SIZE}]. */
    AppearanceChoice withSize(int nextSize) {
        int clamped = clamp(nextSize, MIN_SIZE, MAX_SIZE);
        if (clamped == size) return this;
        return new AppearanceChoice(theme, body, title, code, clamped, titleScale, codeScale);
    }

    /** Return a copy with title scale clamped to [{@link #MIN_TITLE_SCALE}, {@link #MAX_TITLE_SCALE}]. */
    AppearanceChoice withTitleScale(int nextScale) {
        int clamped = clamp(nextScale, MIN_TITLE_SCALE, MAX_TITLE_SCALE);
        if (clamped == titleScale) return this;
        return new AppearanceChoice(theme, body, title, code, size, clamped, codeScale);
    }

    /** Return a copy with code scale clamped to [{@link #MIN_CODE_SCALE}, {@link #MAX_CODE_SCALE}]. */
    AppearanceChoice withCodeScale(int nextScale) {
        int clamped = clamp(nextScale, MIN_CODE_SCALE, MAX_CODE_SCALE);
        if (clamped == codeScale) return this;
        return new AppearanceChoice(theme, body, title, code, size, titleScale, clamped);
    }

    enum Role { BODY, TITLE, CODE }

    String font(Role role, Palette palette) {
        String requested = role == Role.TITLE ? title : role == Role.CODE ? code : body;
        if (!"theme".equals(requested) || "app".equals(theme)) return requested;
        if (role == Role.CODE) return "mono";
        if (palette == null) return "system";
        return role == Role.TITLE ? palette.title : palette.body;
    }

    int scalePercent(Role role) {
        if (role == Role.TITLE) return titleScale;
        if (role == Role.CODE) return codeScale;
        return 100;
    }

    float scaleSp(float original, Role role) {
        if (!Float.isFinite(original) || original <= 0f) return 0f;
        return original * (size / 16f) * (scalePercent(role) / 100f);
    }

    private static String face(JSONObject data, String key) throws JSONException {
        Object raw = data.get(key);
        if (!(raw instanceof String value)) throw new JSONException("Expected a font name");
        if (!isValidFace(value)) throw new JSONException("Unknown font");
        return value;
    }

    private static int number(JSONObject data, String key, int min, int max) throws JSONException {
        Object raw = data.get(key);
        if (!(raw instanceof Number)) throw new JSONException("Expected a number");
        Number value = (Number)raw;
        int result = value.intValue();
        if (value.doubleValue() != result || result < min || result > max)
            throw new JSONException("Invalid size");
        return result;
    }

    // Missing or incompatible web storage must never reset a previously working preference.
    static AppearanceChoice decode(String raw) {
        if (raw == null || raw.length() > LIMIT) return null;
        String trimmed = raw.trim();
        if (!trimmed.startsWith("{")) return null;
        try {
            JSONObject data = new JSONObject(trimmed);
            Object rawTheme = data.get("theme");
            if (!(rawTheme instanceof String theme)) return null;
            if (!isValidTheme(theme)) return null;
            return new AppearanceChoice(theme, face(data, "body"), face(data, "title"), face(data, "code"),
                    number(data, "size", MIN_SIZE, MAX_SIZE),
                    number(data, "titleScale", MIN_TITLE_SCALE, MAX_TITLE_SCALE),
                    number(data, "codeScale", MIN_CODE_SCALE, MAX_CODE_SCALE));
        } catch (JSONException invalid) {
            return null;
        }
    }

    /** Decode raw storage JSON, falling back to {@link #DEFAULT} when missing or invalid. */
    static AppearanceChoice decodeOrDefault(String raw) {
        AppearanceChoice decoded = decode(raw);
        return decoded != null ? decoded : DEFAULT;
    }

    /** Return a copy with {@code nextTheme} if valid, or {@code this} when invalid or unchanged. */
    AppearanceChoice withTheme(String nextTheme) {
        if (!isValidTheme(nextTheme) || nextTheme.equals(theme)) return this;
        return new AppearanceChoice(nextTheme, body, title, code, size, titleScale, codeScale);
    }

    /** Return a copy with {@code nextSize} clamped to [{@link #MIN_SIZE}, {@link #MAX_SIZE}]. */
    AppearanceChoice withSize(int nextSize) {
        int clamped = Math.max(MIN_SIZE, Math.min(MAX_SIZE, nextSize));
        if (clamped == size) return this;
        return new AppearanceChoice(theme, body, title, code, clamped, titleScale, codeScale);
    }

    /** Report whether the resolved palette for the current system mode is a light theme. */
    boolean isLight(boolean dark) {
        Palette resolved = palette(dark);
        return resolved != null && resolved.light;
    }

    /** Rebuild from validated values. Never forward raw WebView input, even for local playback. */
    String encode() {
        try {
            return new JSONObject().put("theme", theme).put("body", body).put("title", title)
                    .put("code", code).put("size", size).put("titleScale", titleScale)
                    .put("codeScale", codeScale).toString();
        } catch (JSONException impossible) {
            throw new IllegalStateException(impossible);
        }
    }

    @Override public boolean equals(Object other) {
        if (this == other) return true;
        if (!(other instanceof AppearanceChoice that)) return false;
        return size == that.size
                && titleScale == that.titleScale
                && codeScale == that.codeScale
                && theme.equals(that.theme)
                && body.equals(that.body)
                && title.equals(that.title)
                && code.equals(that.code);
    }

    @Override public int hashCode() {
        return Objects.hash(theme, body, title, code, size, titleScale, codeScale);
    }

    @Override public String toString() {
        return "AppearanceChoice{theme=" + theme + ", body=" + body + ", title=" + title
                + ", code=" + code + ", size=" + size + ", titleScale=" + titleScale
                + ", codeScale=" + codeScale + "}";
    }
}
