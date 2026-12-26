package today.developing.id.launchpad;

import org.junit.Test;

import java.util.Set;

import static org.junit.Assert.*;

/**
 * Unit tests for {@link AppearanceChoice} palette resolution, theme/face validation,
 * bounded mutators, typography scaling, and strict JSON round-tripping.
 */
public final class AppearanceChoice2143zTest {
    @Test
    public void themeFaceValidationAndAutoResolutionCoverAllPalettes() {
        assertTrue(AppearanceChoice.isValidTheme("auto"));
        assertTrue(AppearanceChoice.isValidTheme("app"));
        assertTrue(AppearanceChoice.isValidTheme("midnight"));
        assertTrue(AppearanceChoice.isValidTheme("sky"));
        assertTrue(AppearanceChoice.isValidTheme("oled"));
        assertFalse(AppearanceChoice.isValidTheme(null));
        assertFalse(AppearanceChoice.isValidTheme(""));
        assertFalse(AppearanceChoice.isValidTheme("neon-unknown"));

        Set<String> names = AppearanceChoice.paletteNames();
        assertTrue(names.contains("app"));
        assertTrue(names.contains("paper"));
        assertFalse(names.contains("auto"));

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
        assertTrue(auto.isLightTheme(false));

        AppearanceChoice oled = AppearanceChoice.DEFAULT.withTheme("oled");
        assertTrue(oled.isTerminal(true));
        assertTrue(oled.isTerminalTheme(false));
        assertFalse(oled.isLight(true));
    }

    @Test
    public void mutatorsClampBoundsAndPreserveIdentityOnNoOp() {
        AppearanceChoice def = AppearanceChoice.DEFAULT;
        assertTrue(def.isDefault());
        assertFalse(def.hasCustomTypography());
        assertSame(def, def.withTheme("invalid-theme"));
        assertSame(def, def.withTheme("app"));

        AppearanceChoice clamped = def.withSize(99).withTitleScale(500).withCodeScale(10);
        assertEquals(AppearanceChoice.MAX_SIZE, clamped.size);
        assertEquals(AppearanceChoice.MAX_TITLE_SCALE, clamped.titleScale);
        assertEquals(AppearanceChoice.MIN_CODE_SCALE, clamped.codeScale);
        assertTrue(clamped.hasCustomTypography());
        assertFalse(clamped.isDefault());

        AppearanceChoice low = def.withSize(1).withTitleScale(1).withCodeScale(999);
        assertEquals(AppearanceChoice.MIN_SIZE, low.size);
        assertEquals(AppearanceChoice.MIN_TITLE_SCALE, low.titleScale);
        assertEquals(AppearanceChoice.MAX_CODE_SCALE, low.codeScale);
    }

    @Test
    public void fontResolutionAndScaleSpHandleRolesAndNonFiniteInputs() {
        AppearanceChoice paper = AppearanceChoice.DEFAULT.withTheme("paper");
        AppearanceChoice.Palette palette = paper.palette(false);
        assertNotNull(palette);
        assertEquals("serif", paper.font(AppearanceChoice.Role.BODY, palette));
        assertEquals("book", paper.font(AppearanceChoice.Role.TITLE, palette));
        assertEquals("mono", paper.font(AppearanceChoice.Role.CODE, palette));
        assertEquals("system", paper.font(AppearanceChoice.Role.BODY, null));

        AppearanceChoice scaled = AppearanceChoice.DEFAULT.withSize(24).withTitleScale(120).withCodeScale(80);
        assertEquals(100, scaled.scalePercent(AppearanceChoice.Role.BODY));
        assertEquals(120, scaled.scalePercent(AppearanceChoice.Role.TITLE));
        assertEquals(80, scaled.scalePercent(AppearanceChoice.Role.CODE));
        assertEquals(24f, scaled.scaleSp(16f, AppearanceChoice.Role.BODY), 0.001f);
        assertEquals(28.8f, scaled.scaleSp(16f, AppearanceChoice.Role.TITLE), 0.001f);
        assertEquals(19.2f, scaled.scaleSp(16f, AppearanceChoice.Role.CODE), 0.001f);
        assertEquals(0f, scaled.scaleSp(0f, AppearanceChoice.Role.BODY), 0.001f);
        assertEquals(0f, scaled.scaleSp(-4f, AppearanceChoice.Role.BODY), 0.001f);
        assertEquals(0f, scaled.scaleSp(Float.NaN, AppearanceChoice.Role.BODY), 0.001f);
        assertEquals(0f, scaled.scaleSp(Float.POSITIVE_INFINITY, AppearanceChoice.Role.BODY), 0.001f);
    }

    @Test
    public void encodeDecodeRoundTripsAndRejectsOutOfRangeOrMalformedJson() {
        AppearanceChoice custom = AppearanceChoice.DEFAULT
                .withTheme("ember")
                .withSize(18)
                .withTitleScale(110)
                .withCodeScale(95);
        AppearanceChoice restored = AppearanceChoice.decode(custom.encode());
        assertEquals(custom, restored);
        assertEquals(custom.hashCode(), restored.hashCode());
        assertTrue(custom.toString().contains("theme=ember"));

        assertNull(AppearanceChoice.decode(null));
        assertNull(AppearanceChoice.decode("[]"));
        assertNull(AppearanceChoice.decode("{\"theme\":\"app\",\"body\":\"theme\",\"title\":\"theme\","
                + "\"code\":\"theme\",\"size\":16.5,\"titleScale\":100,\"codeScale\":100}"));
        assertNull(AppearanceChoice.decode("{\"theme\":\"app\",\"body\":\"theme\",\"title\":\"theme\","
                + "\"code\":\"theme\",\"size\":13,\"titleScale\":100,\"codeScale\":100}"));
        assertEquals(AppearanceChoice.DEFAULT, AppearanceChoice.decodeOrDefault("not-json"));
    }
}
