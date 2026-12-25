package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

public final class AppearanceChoice1736zTest {
    @Test public void decodeOrDefaultFallsBackCleanlyAndPreservesValidInput() {
        assertEquals(AppearanceChoice.DEFAULT, AppearanceChoice.decodeOrDefault(null));
        assertEquals(AppearanceChoice.DEFAULT, AppearanceChoice.decodeOrDefault("not-json"));
        String raw = "{\"theme\":\"paper\",\"body\":\"serif\",\"title\":\"theme\","
                + "\"code\":\"mono\",\"size\":18,\"titleScale\":120,\"codeScale\":110}";
        AppearanceChoice parsed = AppearanceChoice.decodeOrDefault(raw);
        assertEquals("paper", parsed.theme);
        assertEquals(18, parsed.size);
        assertEquals(120, parsed.scalePercent(AppearanceChoice.Role.TITLE));
        assertEquals(110, parsed.scalePercent(AppearanceChoice.Role.CODE));
        assertEquals(100, parsed.scalePercent(AppearanceChoice.Role.BODY));
        assertEquals(100, parsed.scalePercent(null));
        assertTrue(parsed.hasCustomTypography());
    }

    @Test public void paletteTraitsResolveLightAndTerminalAcrossDarkModes() {
        assertFalse(AppearanceChoice.DEFAULT.hasCustomTypography());
        assertFalse(AppearanceChoice.DEFAULT.isLight(true));
        assertFalse(AppearanceChoice.DEFAULT.isTerminal(true));

        AppearanceChoice auto = AppearanceChoice.decodeOrDefault(
                "{\"theme\":\"auto\",\"body\":\"theme\",\"title\":\"theme\","
                + "\"code\":\"theme\",\"size\":16,\"titleScale\":100,\"codeScale\":100}");
        assertFalse(auto.isLight(true));
        assertTrue(auto.isLight(false));
        assertFalse(auto.hasCustomTypography());

        AppearanceChoice oled = AppearanceChoice.decodeOrDefault(
                "{\"theme\":\"oled\",\"body\":\"theme\",\"title\":\"theme\","
                + "\"code\":\"theme\",\"size\":16,\"titleScale\":100,\"codeScale\":100}");
        assertTrue(oled.isTerminal(true));
        assertFalse(oled.isLight(false));
    }
}
