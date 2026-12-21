package today.developing.id.launchpad;

import android.content.res.Configuration;
import android.view.WindowInsetsController;
import org.json.JSONObject;
import org.junit.Test;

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
    }
}
