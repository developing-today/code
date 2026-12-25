package today.developing.id.launchpad;

import android.content.res.Configuration;
import android.view.WindowInsetsController;
import org.json.JSONObject;
import org.junit.Test;

import today.developing.id.launchpad.AppearanceChoice.Palette;
import today.developing.id.launchpad.AppearanceChoice.Role;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNotNull;

/**
 * Additional boundary and null-safety tests for {@link NativeAppearance} pure helpers.
 */
public final class NativeAppearance2127zTest {
    private static final int LIGHT_BARS = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
            | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;

    @Test
    public void classifyRoleBoundariesHonorButtonEditTextBoldAndSpThreshold() {
        assertEquals(Role.TITLE, NativeAppearance.classifyRole(false, false, true, true, 10f));
        assertEquals(Role.CODE, NativeAppearance.classifyRole(false, false, false, false, 12.5f));
        assertEquals(Role.BODY, NativeAppearance.classifyRole(false, false, false, false, 12.51f));
        assertEquals(Role.CODE, NativeAppearance.classifyRole(false, false, false, true, 24f));
        assertEquals(Role.BODY, NativeAppearance.classifyRole(true, false, true, true, 10f));
        assertEquals(Role.BODY, NativeAppearance.classifyRole(false, true, true, true, 10f));
        assertEquals(Role.BODY, NativeAppearance.classifyRole(true, true, true, true, 10f));
    }

    @Test
    public void remapFillAndForegroundReturnInputUnchangedWhenPalettesAreNull() {
        Palette base = AppearanceChoice.DEFAULT.palette(true);
        assertEquals(0xffabcdef, NativeAppearance.remapFill(0xffabcdef, null, base));
        assertEquals(0xffabcdef, NativeAppearance.remapFill(0xffabcdef, base, null));
        assertEquals(0xffabcdef, NativeAppearance.remapForeground(0xffabcdef, true, Role.TITLE, null, base));
        assertEquals(0xffabcdef, NativeAppearance.remapForeground(0xffabcdef, true, Role.TITLE, base, null));
    }

    @Test
    public void remapForegroundMapsBaseTextAndPreservesCustomNonEditTextColors() throws Exception {
        Palette base = AppearanceChoice.DEFAULT.palette(true);
        Palette paper = AppearanceChoice.decode(
                new JSONObject(AppearanceChoice.DEFAULT.encode()).put("theme", "paper").toString()).palette(false);
        assertNotNull(paper);

        assertEquals(paper.text, NativeAppearance.remapForeground(base.text, false, Role.BODY, base, paper));
        assertEquals(paper.text, NativeAppearance.remapForeground(0xff445566, true, Role.BODY, base, paper));
        assertEquals(0xff445566, NativeAppearance.remapForeground(0xff445566, false, Role.TITLE, base, paper));
    }

    @Test
    public void resolvePaletteMasksUnrelatedUiModeBitsAndNullEntryPointsAreNoOps() throws Exception {
        AppearanceChoice auto = AppearanceChoice.decode(
                new JSONObject(AppearanceChoice.DEFAULT.encode()).put("theme", "auto").toString());
        assertNotNull(auto);

        int dayWithExtras = Configuration.UI_MODE_TYPE_TELEVISION | Configuration.UI_MODE_NIGHT_NO;
        int nightWithExtras = Configuration.UI_MODE_TYPE_DESK | Configuration.UI_MODE_NIGHT_YES;

        Palette dayPalette = NativeAppearance.resolvePalette(auto, dayWithExtras);
        Palette nightPalette = NativeAppearance.resolvePalette(auto, nightWithExtras);
        assertEquals(LIGHT_BARS, NativeAppearance.systemBarAppearance(dayPalette));
        assertEquals(0, NativeAppearance.systemBarAppearance(nightPalette));

        // Null-safe UI entry points should silently no-op.
        NativeAppearance.read(null);
        NativeAppearance.offline(null);
        NativeAppearance.apply(null);
        NativeAppearance.applyRow(null, null);
        assertEquals(AppearanceChoice.DEFAULT.palette(true).link, NativeAppearance.link(null));
    }
}
