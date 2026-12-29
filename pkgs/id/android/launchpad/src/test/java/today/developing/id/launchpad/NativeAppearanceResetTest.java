package today.developing.id.launchpad;

import org.json.JSONObject;
import org.junit.Test;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;

import today.developing.id.launchpad.AppearanceChoice.Palette;
import today.developing.id.launchpad.AppearanceChoice.Role;

import static org.junit.Assert.*;

/**
 * Verifies the NativeAppearance DEFAULT reset fix across light -> custom -> DEFAULT transitions
 * and checks key LaunchpadActivity / PlayerActivity / NativeAppearance wiring contracts.
 */
public final class NativeAppearanceResetTest {
    private static String readSource(String rel) throws Exception {
        Path p = Paths.get(rel);
        if (!Files.isRegularFile(p)) {
            p = Paths.get("pkgs/id/android/launchpad").resolve(rel);
        }
        return new String(Files.readAllBytes(p), StandardCharsets.UTF_8);
    }

    @Test public void shouldPaintAllowsResetOnlyForPreviouslyPaintedViews() throws Exception {
        AppearanceChoice paper = AppearanceChoice.decode(
                new JSONObject(AppearanceChoice.DEFAULT.encode()).put("theme", "paper").toString());
        assertNotNull(paper);
        assertFalse(NativeAppearance.shouldPaint(AppearanceChoice.DEFAULT, false));
        assertFalse(NativeAppearance.shouldPaint(null, false));
        assertTrue(NativeAppearance.shouldPaint(paper, false));
        assertTrue(NativeAppearance.shouldPaint(paper, true));
        assertTrue("Switching back to DEFAULT must repaint previously painted views",
                NativeAppearance.shouldPaint(AppearanceChoice.DEFAULT, true));
    }

    @Test public void lightThenCustomThenDefaultRestoresOriginalColorsStrokeSizeAndShadow() throws Exception {
        Palette base = AppearanceChoice.DEFAULT.palette(true);
        AppearanceChoice paperChoice = AppearanceChoice.decode(
                new JSONObject(AppearanceChoice.DEFAULT.encode()).put("theme", "paper").toString());
        AppearanceChoice oledCustomChoice = AppearanceChoice.decode(
                new JSONObject(AppearanceChoice.DEFAULT.encode())
                        .put("theme", "oled")
                        .put("size", 20)
                        .put("titleScale", 120)
                        .toString());
        assertNotNull(paperChoice);
        assertNotNull(oledCustomChoice);

        Palette paper = paperChoice.palette(false);
        Palette oled = oledCustomChoice.palette(true);

        NativeAppearance.StyleState title = new NativeAppearance.StyleState(
                base, base.panel, base.text, 16f, Role.TITLE, false);

        // 1. Light theme ("paper")
        assertTrue(title.transition(paperChoice, paper, base.panel, base.text));
        assertEquals(paper.panel, title.appliedFill);
        assertEquals(paper.text, title.appliedForeground);
        assertEquals(1, title.strokeWidth);
        assertEquals(paper.border, title.strokeColor);
        assertEquals(0f, title.shadowRadius, 0.001f);

        // 2. Custom terminal theme ("oled", 20sp, 120% title scale)
        assertTrue(title.transition(oledCustomChoice, oled, title.appliedFill, title.appliedForeground));
        assertEquals(oled.panel, title.appliedFill);
        assertEquals(oled.text, title.appliedForeground);
        assertEquals(1, title.strokeWidth);
        assertEquals(oled.border, title.strokeColor);
        assertEquals(5f, title.shadowRadius, 0.001f);
        assertTrue("Scaled title size should exceed original 16sp", title.appliedSp > 16f);

        // 3. Reset back to DEFAULT ("app")
        assertTrue(title.transition(AppearanceChoice.DEFAULT, base, title.appliedFill, title.appliedForeground));
        assertEquals(base.panel, title.appliedFill);
        assertEquals(base.text, title.appliedForeground);
        assertEquals(0, title.strokeWidth);
        assertEquals(0, title.strokeColor);
        assertEquals(16f, title.appliedSp, 0.001f);
        assertEquals(0f, title.shadowRadius, 0.001f);

        // Re-applying DEFAULT with unchanged state is a no-op.
        assertFalse(title.transition(AppearanceChoice.DEFAULT, base, title.appliedFill, title.appliedForeground));
    }

    @Test public void editTextCustomColorRestoresExactlyOnDefaultReset() throws Exception {
        Palette base = AppearanceChoice.DEFAULT.palette(true);
        AppearanceChoice paperChoice = AppearanceChoice.DEFAULT.withTheme("paper");
        Palette paper = paperChoice.palette(false);
        int customInk = 0xff334455;

        NativeAppearance.StyleState input = new NativeAppearance.StyleState(
                base, base.panel, customInk, 15f, Role.BODY, true);

        assertTrue(input.transition(paperChoice, paper, base.panel, customInk));
        assertEquals(paper.text, input.appliedForeground);
        assertTrue(input.transition(AppearanceChoice.DEFAULT, base, input.appliedFill, input.appliedForeground));
        assertEquals(customInk, input.appliedForeground);
        assertEquals(base.panel, input.appliedFill);
        assertEquals(0, input.strokeWidth);
    }

    @Test public void authoredBorderStrokeRestoresVerbatimAcrossThemeCycle() throws Exception {
        Palette base = AppearanceChoice.DEFAULT.palette(true);
        AppearanceChoice paperChoice = AppearanceChoice.DEFAULT.withTheme("paper");
        AppearanceChoice oledChoice = AppearanceChoice.DEFAULT.withTheme("oled");
        Palette paper = paperChoice.palette(false);
        Palette oled = oledChoice.palette(true);

        NativeAppearance.StyleState bordered = new NativeAppearance.StyleState(
                base, base.panel, base.text, 1, base.border, 16f, Role.BODY, false);

        assertEquals(1, bordered.strokeWidth);
        assertEquals(base.border, bordered.strokeColor);

        assertTrue(bordered.transition(paperChoice, paper, base.panel, base.text));
        assertEquals(1, bordered.strokeWidth);
        assertEquals(paper.border, bordered.strokeColor);

        assertTrue(bordered.transition(oledChoice, oled, bordered.appliedFill, bordered.appliedForeground));
        assertEquals(1, bordered.strokeWidth);
        assertEquals(oled.border, bordered.strokeColor);

        assertTrue(bordered.transition(AppearanceChoice.DEFAULT, base, bordered.appliedFill, bordered.appliedForeground));
        assertEquals(1, bordered.strokeWidth);
        assertEquals(base.border, bordered.strokeColor);
        assertEquals(base.panel, bordered.appliedFill);
        assertEquals(base.text, bordered.appliedForeground);

        // Non-default choice on base palette (e.g. font size change only) preserves authored border.
        AppearanceChoice bigBase = AppearanceChoice.DEFAULT.withSize(20);
        assertTrue(bordered.transition(bigBase, base, bordered.appliedFill, bordered.appliedForeground));
        assertEquals(1, bordered.strokeWidth);
        assertEquals(base.border, bordered.strokeColor);
        assertTrue(bordered.appliedSp > 16f);

        // DEFAULT choice paired with a non-base palette must still restore authored state cleanly without leaking.
        assertTrue(bordered.transition(AppearanceChoice.DEFAULT, paper, bordered.appliedFill, bordered.appliedForeground));
        assertEquals(base.panel, bordered.appliedFill);
        assertEquals(base.text, bordered.appliedForeground);
        assertEquals(1, bordered.strokeWidth);
        assertEquals(base.border, bordered.strokeColor);
        assertEquals(16f, bordered.appliedSp, 0.001f);
        assertEquals(0f, bordered.shadowRadius, 0.001f);
    }

    @Test public void localSaveAdvancesAppliedRequestToRejectStaleReadReply() {
        NativeAppearance.resetTicketsForTest();
        try {
            long staleTicket = NativeAppearance.beginReadTicket();
            NativeAppearance.markLocalSave();
            assertFalse("Stale async read ticket must be rejected after local save()",
                    NativeAppearance.acceptReadTicket(staleTicket));
            long freshTicket = NativeAppearance.beginReadTicket();
            assertTrue("Fresh read ticket started after local save() must be accepted",
                    NativeAppearance.acceptReadTicket(freshTicket));
        } finally {
            NativeAppearance.resetTicketsForTest();
        }
    }

    @Test public void launchpadActivityAndNativeAppearanceSourceContracts() throws Exception {
        String appearance = readSource("src/main/java/today/developing/id/launchpad/NativeAppearance.java");
        assertFalse("Blanket DEFAULT early return must be removed",
                appearance.contains("choice == AppearanceChoice.DEFAULT) return;"));
        assertTrue(appearance.contains("shouldPaint(choice, original != null)"));
        assertTrue(appearance.contains("markLocalSave();"));
        assertTrue(appearance.contains("ORIGINAL_STROKES"));
        assertTrue(appearance.contains("recordStroke("));

        String launchpad = readSource("src/main/java/today/developing/id/launchpad/LaunchpadActivity.java");
        assertTrue(launchpad.contains("Catalog.FILTERS"));
        assertTrue(launchpad.contains("CatalogIcons.bind("));
        assertTrue(launchpad.contains("showAppearanceDialog"));
        assertTrue(launchpad.contains("showSortDialog"));
        assertTrue(launchpad.contains("buildHeroCard"));
        assertTrue(launchpad.contains("clearQuery"));
        assertTrue(launchpad.contains("rippleCard(PANEL, BORDER, 1)"));
        assertTrue(launchpad.contains("NativeAppearance.recordStroke("));
        assertTrue(launchpad.contains("activeDialog"));
        assertTrue("Theme click must update selection in place instead of recreating dialog",
                launchpad.contains("updateSelection.run();"));

        String player = readSource("src/main/java/today/developing/id/launchpad/PlayerActivity.java");
        assertTrue(player.contains("\"Open Live\""));
        assertTrue(player.contains("liveFallbackUrl("));
        assertTrue(player.contains("private AlertDialog errorDialog;"));
        assertTrue(player.contains("errorDialog.dismiss();"));
        assertTrue(player.contains(".setOnCancelListener("));
        assertTrue(player.contains("String retryUrl = OfflineAssets.page(retryApp);"));
        assertTrue(player.contains("if (retryUrl != null) player.loadUrl(retryUrl);"));
        assertTrue(player.contains("if (!HostedActivity.open(this, liveUrl))"));
    }
}
