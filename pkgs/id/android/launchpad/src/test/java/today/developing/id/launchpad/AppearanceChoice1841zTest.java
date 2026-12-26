package today.developing.id.launchpad;

import org.junit.Test;

import java.util.List;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotEquals;
import static org.junit.Assert.assertTrue;

/**
 * Pure JVM unit tests for AppearanceChoice palette validation, clamping mutators,
 * typography scaling, and JSON encode/decode round-tripping.
 */
public final class AppearanceChoice1841zTest {
    @Test
    public void validThemeAndFaceListsMatchDocumentedContracts() {
        assertTrue(AppearanceChoice.isValidTheme("auto"));
        assertTrue(AppearanceChoice.isValidTheme("app"));
        assertTrue(AppearanceChoice.isValidTheme("midnight"));
        assertTrue(AppearanceChoice.isValidTheme("oled"));
        assertTrue(AppearanceChoice.isValidTheme("contrast"));
        assertFalse(AppearanceChoice.isValidTheme(null));
        assertFalse(AppearanceChoice.isValidTheme(""));
        assertFalse(AppearanceChoice.isValidTheme("neon-purple"));

        assertTrue(AppearanceChoice.isValidFace("theme"));
        assertTrue(AppearanceChoice.isValidFace("sans"));
        assertTrue(AppearanceChoice.isValidFace("serif"));
        assertTrue(AppearanceChoice.isValidFace("mono"));
        assertTrue(AppearanceChoice.isValidFace("terminal"));
        assertTrue(AppearanceChoice.isValidFace("condensed"));
        assertFalse(AppearanceChoice.isValidFace(null));
        assertFalse(AppearanceChoice.isValidFace("papyrus"));

        List<String> palettes = AppearanceChoice.paletteNames();
        assertEquals(15, palettes.size());
        assertTrue(palettes.contains("app"));
        assertTrue(palettes.contains("midnight"));
        assertTrue(palettes.contains("sky"));
        assertTrue(palettes.contains("contrast"));
        assertFalse(palettes.contains("auto"));
    }

    @Test
    public void mutatorsClampBoundsAndRejectUnknownThemes() {
        AppearanceChoice base = AppearanceChoice.DEFAULT;
        assertTrue(base.isDefault());

        assertEquals("app", base.withTheme("unknown").theme);
        assertEquals("ember", base.withTheme("ember").theme);

        assertEquals(AppearanceChoice.MIN_SIZE, base.withSize(4).size);
        assertEquals(AppearanceChoice.MAX_SIZE, base.withSize(99).size);
        assertEquals(20, base.withSize(20).size);

        assertEquals(AppearanceChoice.MIN_TITLE_SCALE, base.withTitleScale(10).titleScale);
        assertEquals(AppearanceChoice.MAX_TITLE_SCALE, base.withTitleScale(300).titleScale);
        assertEquals(125, base.withTitleScale(125).titleScale);

        assertEquals(AppearanceChoice.MIN_CODE_SCALE, base.withCodeScale(20).codeScale);
        assertEquals(AppearanceChoice.MAX_CODE_SCALE, base.withCodeScale(400).codeScale);
        assertEquals(135, base.withCodeScale(135).codeScale);
    }

    @Test
    public void resolvedThemeAndTraitsFollowDarkAndLightModes() {
        AppearanceChoice auto = AppearanceChoice.DEFAULT.withTheme("auto");
        assertEquals("midnight", auto.resolvedTheme(true));
        assertEquals("sky", auto.resolvedTheme(false));
        assertFalse(auto.isLight(true));
        assertTrue(auto.isLight(false));
        assertFalse(auto.isTerminal(true));

        AppearanceChoice paper = AppearanceChoice.DEFAULT.withTheme("paper");
        assertTrue(paper.isLight(true));
        assertTrue(paper.isLight(false));

        AppearanceChoice arch = AppearanceChoice.DEFAULT.withTheme("arch");
        assertTrue(arch.isTerminal(true));
        assertTrue(arch.isTerminal(false));
        assertFalse(arch.isLight(false));
    }

    @Test
    public void scaleSpAndEncodeDecodePreserveCustomTypography() {
        AppearanceChoice custom = AppearanceChoice.DEFAULT
                .withTheme("tide")
                .withSize(20)
                .withTitleScale(120)
                .withCodeScale(90);

        assertFalse(custom.isDefault());
        assertTrue(custom.hasCustomTypography());
        assertEquals(100, custom.scalePercent(AppearanceChoice.Role.BODY));
        assertEquals(120, custom.scalePercent(AppearanceChoice.Role.TITLE));
        assertEquals(90, custom.scalePercent(AppearanceChoice.Role.CODE));
        assertEquals(20.0f, custom.scaleSp(16.0f, AppearanceChoice.Role.BODY), 0.01f);
        assertEquals(24.0f, custom.scaleSp(16.0f, AppearanceChoice.Role.TITLE), 0.01f);
        assertEquals(18.0f, custom.scaleSp(16.0f, AppearanceChoice.Role.CODE), 0.01f);

        String encoded = custom.encode();
        AppearanceChoice decoded = AppearanceChoice.decode(encoded);
        assertEquals(custom, decoded);
        assertEquals(custom.hashCode(), decoded.hashCode());
        assertNotEquals(AppearanceChoice.DEFAULT, decoded);
    }
}
