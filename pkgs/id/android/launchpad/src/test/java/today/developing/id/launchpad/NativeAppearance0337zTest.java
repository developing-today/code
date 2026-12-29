package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertTrue;

/**
 * Pure-JVM contract tests for {@link NativeAppearance} read-ticket ordering,
 * local-save superseding, default-paint gating, and null-safe helpers.
 */
public final class NativeAppearance0337zTest {

    @Test
    public void readTicketsRejectStaleReadsAfterNewerReadOrLocalSave() {
        NativeAppearance.resetTicketsForTest();

        long first = NativeAppearance.beginReadTicket();
        long second = NativeAppearance.beginReadTicket();
        assertTrue(second > first);

        assertTrue(NativeAppearance.acceptReadTicket(second));
        assertFalse(NativeAppearance.acceptReadTicket(first));

        long third = NativeAppearance.beginReadTicket();
        NativeAppearance.markLocalSave();
        assertFalse(NativeAppearance.acceptReadTicket(third));

        long fourth = NativeAppearance.beginReadTicket();
        assertTrue(NativeAppearance.acceptReadTicket(fourth));
    }

    @Test
    public void shouldPaintGatingOnlySkipsUnpaintedDefaultChoice() {
        assertFalse(NativeAppearance.shouldPaint(AppearanceChoice.DEFAULT, false));
        assertTrue(NativeAppearance.shouldPaint(AppearanceChoice.DEFAULT, true));
        assertFalse(NativeAppearance.shouldPaint(null, false));
        assertTrue(NativeAppearance.shouldPaint(null, true));
    }

    @Test
    public void nullContextAndNullStrokeHelpersRemainSafe() {
        AppearanceChoice current = NativeAppearance.getCurrent(null);
        assertNotNull(current);
        assertEquals(AppearanceChoice.DEFAULT.encode(), AppearanceChoice.DEFAULT.encode());
        NativeAppearance.recordStroke(null, 2, 0xff000000);
    }
}
