package today.developing.id.launchpad;

import org.junit.Test;

import java.util.Set;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertSame;
import static org.junit.Assert.assertTrue;

/** Pure-JVM JUnit 4 unit tests for {@link AppearanceChoice} palettes, clamping, typography, and JSON codec (Refs #5199). */
public final class AppearanceChoice1337zTest {

    @Test
    public void builtInPalettesAndThemeValidationCoverLightAndTerminalClassification() {
        Set<String> palettes = AppearanceChoice.paletteNames();
        assertEquals(15, palettes.size());
        assertTrue(AppearanceChoice.isValidTheme("auto"));
        assertTrue(AppearanceChoice.isValidTheme("app"));
        assertTrue(AppearanceChoice.isValidTheme("midnight"));
        assertTrue(AppearanceChoice.isValidTheme("oled"));
        assertTrue(AppearanceChoice.isValidTheme("paper"));
        assertFalse(AppearanceChoice.isValidTheme(null));
        assertFalse(AppearanceChoice.isValidTheme(""));
        assertFalse(AppearanceChoice.isValidTheme("neon-unknown"));

        assertTrue(AppearanceChoice.isValidFace("theme"));
        assertTrue(AppearanceChoice.isValidFace("terminal"));
        assertTrue(AppearanceChoice.isValidFace("condensed"));
        assertFalse(AppearanceChoice.isValidFace(null));
        assertFalse(AppearanceChoice.isValidFace("comic-sans"));

        AppearanceChoice auto = AppearanceChoice.DEFAULT.withTheme("auto");
        assertEquals("midnight", auto.resolvedTheme(true));
        assertEquals("sky", auto.resolvedTheme(false));
        assertFalse(auto.isLight(true));
        assertTrue(auto.isLight(false));
        assertFalse(auto.isLightTheme(true));
        assertTrue(auto.isLightTheme(false));

        AppearanceChoice oled = AppearanceChoice.DEFAULT.withTheme("oled");
        assertTrue(oled.isTerminal(true));
        assertTrue(oled.isTerminalTheme(true));
        assertFalse(oled.isLight(true));
    }

    @Test
    public void fluentMutatorsClampBoundsAndPreserveIdentityOnNoOp() {
        assertTrue(AppearanceChoice.DEFAULT.isDefault());
        assertFalse(AppearanceChoice.DEFAULT.hasCustomTypography());

        assertSame(AppearanceChoice.DEFAULT, AppearanceChoice.DEFAULT.withTheme("invalid"));
        assertSame(AppearanceChoice.DEFAULT, AppearanceChoice.DEFAULT.withTheme("app"));
        assertSame(AppearanceChoice.DEFAULT, AppearanceChoice.DEFAULT.withSize(16));
        assertSame(AppearanceChoice.DEFAULT, AppearanceChoice.DEFAULT.withTitleScale(100));
        assertSame(AppearanceChoice.DEFAULT, AppearanceChoice.DEFAULT.withCodeScale(100));

        AppearanceChoice clampedLow = AppearanceChoice.DEFAULT
                .withSize(1)
                .withTitleScale(10)
                .withCodeScale(20);
        assertEquals(AppearanceChoice.MIN_SIZE, clampedLow.size);
        assertEquals(AppearanceChoice.MIN_TITLE_SCALE, clampedLow.titleScale);
        assertEquals(AppearanceChoice.MIN_CODE_SCALE, clampedLow.codeScale);
        assertTrue(clampedLow.hasCustomTypography());

        AppearanceChoice clampedHigh = AppearanceChoice.DEFAULT
                .withSize(999)
                .withTitleScale(999)
                .withCodeScale(999);
        assertEquals(AppearanceChoice.MAX_SIZE, clampedHigh.size);
        assertEquals(AppearanceChoice.MAX_TITLE_SCALE, clampedHigh.titleScale);
        assertEquals(AppearanceChoice.MAX_CODE_SCALE, clampedHigh.codeScale);
    }

    @Test
    public void fontResolutionAndScaleSpHandleAppThemeNullPaletteAndNonFiniteInputs() {
        AppearanceChoice paper = AppearanceChoice.DEFAULT.withTheme("paper").withSize(24).withTitleScale(150).withCodeScale(120);
        AppearanceChoice.Palette paperPalette = paper.palette(false);
        assertNotNull(paperPalette);
        assertEquals("serif", paper.font(AppearanceChoice.Role.BODY, paperPalette));
        assertEquals("book", paper.font(AppearanceChoice.Role.TITLE, paperPalette));
        assertEquals("mono", paper.font(AppearanceChoice.Role.CODE, paperPalette));
        assertEquals("system", paper.font(AppearanceChoice.Role.BODY, null));
        assertEquals("theme", AppearanceChoice.DEFAULT.font(AppearanceChoice.Role.BODY, paperPalette));

        assertEquals(100, paper.scalePercent(AppearanceChoice.Role.BODY));
        assertEquals(150, paper.scalePercent(AppearanceChoice.Role.TITLE));
        assertEquals(120, paper.scalePercent(AppearanceChoice.Role.CODE));

        assertEquals(24f, paper.scaleSp(16f, AppearanceChoice.Role.BODY), 0.001f);
        assertEquals(36f, paper.scaleSp(16f, AppearanceChoice.Role.TITLE), 0.001f);
        assertEquals(0f, paper.scaleSp(0f, AppearanceChoice.Role.BODY), 0.001f);
        assertEquals(0f, paper.scaleSp(-4f, AppearanceChoice.Role.BODY), 0.001f);
        assertEquals(0f, paper.scaleSp(Float.NaN, AppearanceChoice.Role.BODY), 0.001f);
    }

    @Test
    public void encodeDecodeRoundTripAndMalformedRejectionAreStrict() {
        AppearanceChoice custom = AppearanceChoice.DEFAULT
                .withTheme("ember")
                .withSize(20)
                .withTitleScale(125)
                .withCodeScale(110);
        String encoded = custom.encode();
        AppearanceChoice decoded = AppearanceChoice.decode(encoded);
        assertEquals(custom, decoded);
        assertEquals(custom.hashCode(), decoded.hashCode());
        assertTrue(custom.toString().contains("theme=ember"));

        assertNull(AppearanceChoice.decode(null));
        assertNull(AppearanceChoice.decode(""));
        assertNull(AppearanceChoice.decode("[]"));
        assertNull(AppearanceChoice.decode("{\"theme\":\"unknown\"}"));
        assertEquals(AppearanceChoice.DEFAULT, AppearanceChoice.decodeOrDefault("not-json"));

        // Oversize payload (> LIMIT) must fail closed before JSON parsing.
        StringBuilder huge = new StringBuilder(AppearanceChoice.LIMIT + 32);
        huge.append("{\"theme\":\"app\",\"pad\":\"");
        for (int i = 0; i < AppearanceChoice.LIMIT; i++) {
            huge.append('a');
        }
        huge.append("\"}");
        assertNull(AppearanceChoice.decode(huge.toString()));

        // Fractional size or out-of-range scale must be rejected.
        String fractional = "{\"theme\":\"app\",\"body\":\"theme\",\"title\":\"theme\",\"code\":\"theme\",\"size\":16.5,\"titleScale\":100,\"codeScale\":100}";
        assertNull(AppearanceChoice.decode(fractional));
    }
}
