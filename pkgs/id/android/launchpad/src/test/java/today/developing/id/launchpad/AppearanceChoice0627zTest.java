package today.developing.id.launchpad;

import org.junit.Test;

import java.util.Set;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotEquals;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertSame;
import static org.junit.Assert.assertTrue;

public class AppearanceChoice0627zTest {
    @Test
    public void paletteNamesAndThemeFaceValidationCoverBuiltIns() {
        Set<String> names = AppearanceChoice.paletteNames();
        assertEquals(15, names.size());
        assertTrue(names.contains("app"));
        assertTrue(names.contains("midnight"));
        assertTrue(names.contains("oled"));
        assertTrue(names.contains("paper"));
        assertTrue(names.contains("contrast"));

        assertTrue(AppearanceChoice.isValidTheme("auto"));
        assertTrue(AppearanceChoice.isValidTheme("oled"));
        assertFalse(AppearanceChoice.isValidTheme("neon"));
        assertFalse(AppearanceChoice.isValidTheme(null));

        assertTrue(AppearanceChoice.isValidFace("theme"));
        assertTrue(AppearanceChoice.isValidFace("terminal"));
        assertTrue(AppearanceChoice.isValidFace("condensed"));
        assertFalse(AppearanceChoice.isValidFace("comic-sans"));
        assertFalse(AppearanceChoice.isValidFace(null));
    }

    @Test(expected = UnsupportedOperationException.class)
    public void paletteNamesSetIsUnmodifiable() {
        AppearanceChoice.paletteNames().add("custom");
    }

    @Test
    public void autoResolutionLightAndTerminalPredicatesMatchPalettes() {
        AppearanceChoice auto = AppearanceChoice.DEFAULT.withTheme("auto");
        assertEquals("midnight", auto.resolvedTheme(true));
        assertEquals("sky", auto.resolvedTheme(false));
        assertFalse(auto.isLight(true));
        assertFalse(auto.isLightTheme(true));
        assertTrue(auto.isLight(false));
        assertTrue(auto.isLightTheme(false));

        AppearanceChoice oled = AppearanceChoice.DEFAULT.withTheme("oled");
        assertTrue(oled.isTerminal(true));
        assertTrue(oled.isTerminalTheme(false));
        assertFalse(oled.isLight(false));

        AppearanceChoice paper = AppearanceChoice.DEFAULT.withTheme("paper");
        assertTrue(paper.isLight(true));
        assertFalse(paper.isTerminal(true));
    }

    @Test
    public void immutableWithersClampBoundsAndReuseInstanceWhenUnchanged() {
        AppearanceChoice def = AppearanceChoice.DEFAULT;
        assertTrue(def.isDefault());
        assertFalse(def.hasCustomTypography());

        assertSame(def, def.withTheme("invalid"));
        assertSame(def, def.withTheme("app"));
        assertSame(def, def.withSize(16));
        assertSame(def, def.withTitleScale(100));
        assertSame(def, def.withCodeScale(100));

        AppearanceChoice clampedLow = def.withSize(2).withTitleScale(10).withCodeScale(5);
        assertEquals(AppearanceChoice.MIN_SIZE, clampedLow.size);
        assertEquals(AppearanceChoice.MIN_TITLE_SCALE, clampedLow.titleScale);
        assertEquals(AppearanceChoice.MIN_CODE_SCALE, clampedLow.codeScale);
        assertTrue(clampedLow.hasCustomTypography());
        assertFalse(clampedLow.isDefault());

        AppearanceChoice clampedHigh = def.withSize(99).withTitleScale(500).withCodeScale(500);
        assertEquals(AppearanceChoice.MAX_SIZE, clampedHigh.size);
        assertEquals(AppearanceChoice.MAX_TITLE_SCALE, clampedHigh.titleScale);
        assertEquals(AppearanceChoice.MAX_CODE_SCALE, clampedHigh.codeScale);
    }

    @Test
    public void fontScaleDecodeLimitsAndValueSemantics() {
        AppearanceChoice custom = AppearanceChoice.DEFAULT
                .withTheme("paper")
                .withSize(20)
                .withTitleScale(120)
                .withCodeScale(90);

        AppearanceChoice.Palette palette = custom.palette(false);
        assertNotNull(palette);
        assertEquals("serif", custom.font(AppearanceChoice.Role.BODY, palette));
        assertEquals("book", custom.font(AppearanceChoice.Role.TITLE, palette));
        assertEquals("mono", custom.font(AppearanceChoice.Role.CODE, palette));
        assertEquals("system", custom.font(AppearanceChoice.Role.BODY, null));

        assertEquals(100, custom.scalePercent(AppearanceChoice.Role.BODY));
        assertEquals(120, custom.scalePercent(AppearanceChoice.Role.TITLE));
        assertEquals(90, custom.scalePercent(AppearanceChoice.Role.CODE));

        assertEquals(0f, custom.scaleSp(0f, AppearanceChoice.Role.BODY), 1e-6f);
        assertEquals(0f, custom.scaleSp(-4f, AppearanceChoice.Role.BODY), 1e-6f);
        assertEquals(0f, custom.scaleSp(Float.NaN, AppearanceChoice.Role.BODY), 1e-6f);
        assertEquals(20f, custom.scaleSp(16f, AppearanceChoice.Role.BODY), 1e-4f);
        assertEquals(24f, custom.scaleSp(16f, AppearanceChoice.Role.TITLE), 1e-4f);
        assertEquals(18f, custom.scaleSp(16f, AppearanceChoice.Role.CODE), 1e-4f);

        StringBuilder oversized = new StringBuilder();
        for (int i = 0; i <= AppearanceChoice.LIMIT; i++) oversized.append('a');
        assertNull(AppearanceChoice.decode(oversized.toString()));
        assertSame(AppearanceChoice.DEFAULT, AppearanceChoice.decodeOrDefault("not-json"));

        AppearanceChoice roundTripped = AppearanceChoice.decode(custom.encode());
        assertEquals(custom, roundTripped);
        assertEquals(custom.hashCode(), roundTripped.hashCode());
        assertNotEquals(AppearanceChoice.DEFAULT, custom);
        assertTrue(custom.toString().contains("theme=paper"));
    }
}
