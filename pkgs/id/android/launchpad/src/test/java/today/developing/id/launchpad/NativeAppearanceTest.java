package today.developing.id.launchpad;

import android.content.res.Configuration;
import android.view.WindowInsetsController;
import org.json.JSONObject;
import org.junit.Test;

import today.developing.id.launchpad.AppearanceChoice.Palette;
import today.developing.id.launchpad.AppearanceChoice.Role;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNotNull;

public final class NativeAppearanceTest {
    private static final int DARK_ICONS = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
            | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;

    private static void assertAppearance(String theme, int nightMode, int background, int icons)
            throws Exception {
        JSONObject values = new JSONObject(AppearanceChoice.DEFAULT.encode()).put("theme", theme);
        AppearanceChoice choice = AppearanceChoice.decode(values.toString());
        assertNotNull(theme, choice);
        AppearanceChoice.Palette result = NativeAppearance.resolvePalette(
                choice, Configuration.UI_MODE_TYPE_CAR | nightMode);
        String example = theme + " / " + nightMode;
        assertEquals(example + " background beneath bars", background, result.background);
        assertEquals(example + " system bar icons", icons, NativeAppearance.systemBarAppearance(result));
    }

    @Test public void explicitAndSystemThemesResolveBarColorsAndIcons() throws Exception {
        int day = Configuration.UI_MODE_NIGHT_NO;
        int night = Configuration.UI_MODE_NIGHT_YES;
        assertAppearance("paper", day, 0xfff6f0df, DARK_ICONS);
        assertAppearance("paper", night, 0xfff6f0df, DARK_ICONS);
        assertAppearance("midnight", day, 0xff0b111c, 0);
        assertAppearance("midnight", night, 0xff0b111c, 0);
        assertAppearance("auto", day, 0xfff1f6ff, DARK_ICONS);
        assertAppearance("auto", night, 0xff0b111c, 0);
    }

    @Test public void nullChoiceAndNullPaletteFailSafelyToDefaults() {
        AppearanceChoice.Palette dayDefault = NativeAppearance.resolvePalette(null, Configuration.UI_MODE_NIGHT_NO);
        AppearanceChoice.Palette nightDefault = NativeAppearance.resolvePalette(null, Configuration.UI_MODE_NIGHT_YES);
        assertEquals(AppearanceChoice.DEFAULT.palette(false).background, dayDefault.background);
        assertEquals(AppearanceChoice.DEFAULT.palette(true).background, nightDefault.background);
        assertEquals(0, NativeAppearance.systemBarAppearance(null));
        assertEquals(AppearanceChoice.DEFAULT.palette(true).link, NativeAppearance.link(null));
    }

    @Test public void classifyRoleDistinguishesLabelsButtonsAndInputs() {
        assertEquals(Role.TITLE, NativeAppearance.classifyRole(false, false, true, false, 18f));
        assertEquals(Role.CODE, NativeAppearance.classifyRole(false, false, false, true, 16f));
        assertEquals(Role.CODE, NativeAppearance.classifyRole(false, false, false, false, 12.5f));
        assertEquals(Role.BODY, NativeAppearance.classifyRole(false, false, false, false, 16f));
        assertEquals(Role.BODY, NativeAppearance.classifyRole(true, false, true, true, 11f));
        assertEquals(Role.BODY, NativeAppearance.classifyRole(false, true, true, true, 11f));
    }

    @Test public void remapFillAndForegroundTranslateBaseTokensAndTerminalCodeAccent() throws Exception {
        Palette base = AppearanceChoice.DEFAULT.palette(true);
        Palette oled = AppearanceChoice.decode(
                new JSONObject(AppearanceChoice.DEFAULT.encode()).put("theme", "oled").toString()).palette(true);
        Palette paper = AppearanceChoice.decode(
                new JSONObject(AppearanceChoice.DEFAULT.encode()).put("theme", "paper").toString()).palette(false);
        assertNotNull(oled);
        assertNotNull(paper);

        assertEquals(paper.background, NativeAppearance.remapFill(base.background, base, paper));
        assertEquals(paper.panel, NativeAppearance.remapFill(base.panel, base, paper));
        assertEquals(paper.raised, NativeAppearance.remapFill(base.raised, base, paper));
        assertEquals(paper.accent, NativeAppearance.remapFill(base.accent, base, paper));
        assertEquals(0xff123456, NativeAppearance.remapFill(0xff123456, base, paper));
        assertEquals(0xff123456, NativeAppearance.remapFill(0xff123456, null, paper));

        assertEquals(paper.onAccent, NativeAppearance.remapForeground(base.background, false, Role.BODY, base, paper));
        assertEquals(paper.muted, NativeAppearance.remapForeground(base.muted, false, Role.BODY, base, paper));
        assertEquals(paper.link, NativeAppearance.remapForeground(base.link, false, Role.BODY, base, paper));
        assertEquals(paper.accent, NativeAppearance.remapForeground(base.accent, false, Role.CODE, base, paper));
        assertEquals(oled.warm, NativeAppearance.remapForeground(base.accent, false, Role.CODE, base, oled));
        assertEquals(oled.accent, NativeAppearance.remapForeground(base.accent, false, Role.BODY, base, oled));
        assertEquals(paper.text, NativeAppearance.remapForeground(0xff123456, true, Role.BODY, base, paper));
        assertEquals(0xff123456, NativeAppearance.remapForeground(0xff123456, false, Role.BODY, base, paper));
    }
}
