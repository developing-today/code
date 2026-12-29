package today.developing.id.launchpad;

import org.junit.Before;
import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertTrue;

public final class NativeAppearance0752zTest {

    @Before
    public void resetTickets() {
        NativeAppearance.resetTicketsForTest();
    }

    @Test
    public void readTicketsRejectStaleReadsAfterNewerReadOrLocalSave() {
        long t1 = NativeAppearance.beginReadTicket();
        long t2 = NativeAppearance.beginReadTicket();
        assertTrue(t2 > t1);

        assertTrue(NativeAppearance.acceptReadTicket(t2));
        assertFalse(NativeAppearance.acceptReadTicket(t1));

        long t3 = NativeAppearance.beginReadTicket();
        NativeAppearance.markLocalSave();
        assertFalse(NativeAppearance.acceptReadTicket(t3));

        long t4 = NativeAppearance.beginReadTicket();
        assertTrue(NativeAppearance.acceptReadTicket(t4));
    }

    @Test
    public void shouldPaintSkipsUnpaintedDefaultAndRepaintsPreviouslyPaintedDefault() {
        assertFalse(NativeAppearance.shouldPaint(null, false));
        assertTrue(NativeAppearance.shouldPaint(null, true));
        assertFalse(NativeAppearance.shouldPaint(AppearanceChoice.DEFAULT, false));
        assertTrue(NativeAppearance.shouldPaint(AppearanceChoice.DEFAULT, true));
    }

    @Test
    public void getCurrentNullContextNeverReturnsNullAndStrokeStoresDimensions() {
        assertNotNull(NativeAppearance.getCurrent(null));

        NativeAppearance.recordStroke(null, 2, 0xff112233);
        NativeAppearance.Stroke stroke = new NativeAppearance.Stroke(3, 0xff445566);
        assertEquals(3, stroke.widthPx);
        assertEquals(0xff445566, stroke.color);
    }
}
