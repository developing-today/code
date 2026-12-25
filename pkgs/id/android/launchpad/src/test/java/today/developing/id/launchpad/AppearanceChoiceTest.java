package today.developing.id.launchpad;

import org.json.JSONObject;
import org.junit.Test;

import today.developing.id.launchpad.AppearanceChoice.Role;

import static org.junit.Assert.*;

public class AppearanceChoiceTest {
    private JSONObject defaults() throws Exception {
        return new JSONObject(AppearanceChoice.DEFAULT.encode());
    }

    @Test public void keepsOnlyValidatedPreferences() throws Exception {
        JSONObject raw = defaults().put("theme", "oled").put("body", "system")
                .put("title", "book").put("code", "terminal").put("size", 24)
                .put("titleScale", 80).put("codeScale", 160).put("extra", "private");
        AppearanceChoice choice = AppearanceChoice.decode(raw.toString());
        assertNotNull(choice);
        String encoded = choice.encode();
        assertFalse(encoded.contains("extra"));
        assertFalse(encoded.contains("private"));
        AppearanceChoice restored = AppearanceChoice.decode(encoded);
        assertNotNull(restored);
        assertEquals("oled", restored.theme);
        assertEquals("system", restored.body);
        assertEquals("book", restored.title);
        assertEquals("terminal", restored.code);
        assertEquals(24, restored.size);
        assertEquals(80, restored.titleScale);
        assertEquals(160, restored.codeScale);
    }

    @Test public void missingOrInvalidPreferencesCannotReplaceALocalChoice() throws Exception {
        assertNull(AppearanceChoice.decode(null));
        assertNull(AppearanceChoice.decode("null"));
        assertNull(AppearanceChoice.decode("{"));
        assertNull(AppearanceChoice.decode("{}"));
        assertNull(AppearanceChoice.decode(defaults().put("theme", "unknown").toString()));
        assertNull(AppearanceChoice.decode(defaults().put("body", "system');alert(0)//").toString()));
        assertNull(AppearanceChoice.decode(defaults().put("title", "unknown").toString()));
        assertNull(AppearanceChoice.decode(defaults().put("code", "unknown").toString()));
        assertNull(AppearanceChoice.decode(defaults().put("size", "18").toString()));
        assertNull(AppearanceChoice.decode(defaults().put("size", 17.5).toString()));
        assertNull(AppearanceChoice.decode(defaults().put("size", 13).toString()));
        assertNull(AppearanceChoice.decode(defaults().put("size", 25).toString()));
        assertNull(AppearanceChoice.decode(defaults().put("titleScale", 151).toString()));
        assertNull(AppearanceChoice.decode(defaults().put("codeScale", 79).toString()));
        assertNull(AppearanceChoice.decode(defaults().put("extra", new String(new char[512])).toString()));
    }

    private AppearanceChoice theme(String key) throws Exception {
        AppearanceChoice choice = AppearanceChoice.decode(defaults().put("theme", key).toString());
        assertNotNull(key, choice);
        return choice;
    }

    @Test public void deviceAndTerminalThemesFollowTheirWebPalettes() throws Exception {
        AppearanceChoice auto = theme("auto");
        assertSame(theme("sky").palette(false), auto.palette(false));
        assertSame(theme("midnight").palette(true), auto.palette(true));
        assertTrue(auto.palette(false).light);
        assertFalse(auto.palette(true).light);
        for (String name : new String[]{"oled", "sneak", "arch", "mech"}) {
            AppearanceChoice.Palette p = theme(name).palette(false);
            assertEquals(0xff000000, p.background);
            assertTrue(p.terminal);
        }
        AppearanceChoice.Palette oled = theme("oled").palette(true);
        assertEquals(0xff51ffab, oled.accent);
        assertEquals(0xff59b8ff, oled.link);
        assertEquals(0xffffc05c, oled.warm);
    }

    @Test public void typeRolesUseIndependentDefaultsAndScaleFromAuthoredSp() throws Exception {
        AppearanceChoice style = AppearanceChoice.decode(defaults().put("theme", "paper")
                .put("size", 20).put("body", "system").put("titleScale", 120)
                .put("codeScale", 80).toString());
        assertNotNull(style);
        AppearanceChoice.Palette paper = style.palette(false);
        assertEquals("system", style.font(Role.BODY, paper));
        assertEquals("book", style.font(Role.TITLE, paper));
        assertEquals("mono", style.font(Role.CODE, paper));
        assertEquals(20, style.scaleSp(16, Role.BODY), 0.01);
        assertEquals(36, style.scaleSp(24, Role.TITLE), 0.01);
        assertEquals(12, style.scaleSp(12, Role.CODE), 0.01);
        assertEquals(24, AppearanceChoice.DEFAULT.scaleSp(24, Role.TITLE), 0.01);
        assertEquals("mono", style.font(Role.CODE, null));
        assertEquals("system", style.font(Role.TITLE, null));
        assertEquals(0f, style.scaleSp(Float.NaN, Role.BODY), 0.001f);
        assertEquals(0f, style.scaleSp(-12f, Role.TITLE), 0.001f);
        assertEquals(0f, style.scaleSp(Float.POSITIVE_INFINITY, Role.CODE), 0.001f);
    }

    @Test public void decodeTrimsBoundedWhitespaceAndRejectsNonStringFields() throws Exception {
        AppearanceChoice trimmed = AppearanceChoice.decode("  " + defaults().put("theme", "oled").toString() + " \n");
        assertNotNull(trimmed);
        assertEquals("oled", trimmed.theme);

        assertNull(AppearanceChoice.decode(defaults().put("theme", 42).toString()));
        assertNull(AppearanceChoice.decode(defaults().put("theme", JSONObject.NULL).toString()));
        assertNull(AppearanceChoice.decode(defaults().put("body", true).toString()));
    }

    @Test public void allPalettesUseReadableSmallText() throws Exception {
        for (String name : new String[]{"app", "midnight", "oled", "sneak", "arch", "mech", "plum",
                "tide", "ember", "rose", "paper", "meadow", "sky", "ink", "contrast"}) {
            AppearanceChoice.Palette p = theme(name).palette(true);
            for (int surface : new int[]{p.background, p.panel, p.raised}) {
                for (int foreground : new int[]{p.text, p.muted, p.link, p.accent, p.warm}) {
                    assertTrue(name + " text " + Integer.toHexString(foreground)
                            + " on " + Integer.toHexString(surface), contrast(foreground, surface) >= 4.5);
                }
            }
            assertTrue(name + " button", contrast(p.onAccent, p.accent) >= 4.5);
        }
    }

    private static double linear(int byteValue) {
        double v = (byteValue & 255) / 255.0;
        return v <= 0.04045 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4);
    }

    private static double luminance(int color) {
        return 0.2126 * linear(color >>> 16) + 0.7152 * linear(color >>> 8) + 0.0722 * linear(color);
    }

    @Test public void validationResolutionAndValueSemanticsStayConsistent() throws Exception {
        assertTrue(AppearanceChoice.isValidTheme("auto"));
        assertTrue(AppearanceChoice.isValidTheme("oled"));
        assertFalse(AppearanceChoice.isValidTheme(null));
        assertFalse(AppearanceChoice.isValidTheme("neon"));

        assertTrue(AppearanceChoice.isValidFace("theme"));
        assertTrue(AppearanceChoice.isValidFace("condensed"));
        assertFalse(AppearanceChoice.isValidFace(null));
        assertFalse(AppearanceChoice.isValidFace("comic"));

        assertEquals(15, AppearanceChoice.paletteNames().size());
        assertTrue(AppearanceChoice.paletteNames().contains("app"));
        assertFalse(AppearanceChoice.paletteNames().contains("auto"));

        AppearanceChoice auto = theme("auto");
        assertEquals("sky", auto.resolvedTheme(false));
        assertEquals("midnight", auto.resolvedTheme(true));
        assertEquals("oled", theme("oled").resolvedTheme(false));

        AppearanceChoice decodedDefault = AppearanceChoice.decode(AppearanceChoice.DEFAULT.encode());
        assertNotNull(decodedDefault);
        assertTrue(AppearanceChoice.DEFAULT.isDefault());
        assertTrue(decodedDefault.isDefault());
        assertEquals(AppearanceChoice.DEFAULT, decodedDefault);
        assertEquals(AppearanceChoice.DEFAULT.hashCode(), decodedDefault.hashCode());
        assertFalse(auto.isDefault());
        assertNotEquals(AppearanceChoice.DEFAULT, auto);
        assertTrue(auto.toString().contains("theme=auto"));
    }

    private static double contrast(int a, int b) {
        double x = luminance(a), y = luminance(b);
        return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
    }
}
