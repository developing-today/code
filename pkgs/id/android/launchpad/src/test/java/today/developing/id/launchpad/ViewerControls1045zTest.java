package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

public final class ViewerControls1045zTest {

    @Test
    public void constantsMatchSupportedTextScaleRange() {
        assertEquals(0xff101922, ViewerControls.DARK_SURFACE);
        assertEquals(85, ViewerControls.MIN_TEXT_SCALE);
        assertEquals(150, ViewerControls.MAX_TEXT_SCALE);
        assertEquals(100, ViewerControls.DEFAULT_TEXT_SCALE);
        assertEquals(5, ViewerControls.TEXT_SCALE_STEP);
        assertEquals(13, ViewerControls.TEXT_SCALE_MAX_PROGRESS);
    }

    @Test
    public void initialFullPrefersSavedFlagOverPreference() {
        assertTrue(ViewerControls.initialFull(Boolean.TRUE, false));
        assertTrue(ViewerControls.initialFull(Boolean.TRUE, true));
        assertFalse(ViewerControls.initialFull(Boolean.FALSE, true));
        assertFalse(ViewerControls.initialFull(Boolean.FALSE, false));
        assertTrue(ViewerControls.initialFull(null, true));
        assertFalse(ViewerControls.initialFull(null, false));
    }

    @Test
    public void clampTextScaleBoundsExtremesAndPreservesInterior() {
        assertEquals(85, ViewerControls.clampTextScale(Integer.MIN_VALUE));
        assertEquals(85, ViewerControls.clampTextScale(0));
        assertEquals(85, ViewerControls.clampTextScale(84));
        assertEquals(85, ViewerControls.clampTextScale(85));
        assertEquals(100, ViewerControls.clampTextScale(100));
        assertEquals(123, ViewerControls.clampTextScale(123));
        assertEquals(150, ViewerControls.clampTextScale(150));
        assertEquals(150, ViewerControls.clampTextScale(151));
        assertEquals(150, ViewerControls.clampTextScale(Integer.MAX_VALUE));
    }

    @Test
    public void textScaleProgressAndProgressToTextScaleRoundTripAcrossAllSteps() {
        for (int progress = 0; progress <= ViewerControls.TEXT_SCALE_MAX_PROGRESS; progress++) {
            int scale = ViewerControls.progressToTextScale(progress);
            assertEquals(85 + progress * 5, scale);
            assertEquals(progress, ViewerControls.textScaleProgress(scale));
        }

        // Non-multiples floor within the step bucket.
        assertEquals(0, ViewerControls.textScaleProgress(89));
        assertEquals(1, ViewerControls.textScaleProgress(90));
        assertEquals(12, ViewerControls.textScaleProgress(149));
        assertEquals(13, ViewerControls.textScaleProgress(150));

        // Out-of-range progress values clamp cleanly.
        assertEquals(85, ViewerControls.progressToTextScale(-10));
        assertEquals(150, ViewerControls.progressToTextScale(99));
    }

    @Test
    public void textZoomClampsBaselineAndScaleAndRoundsCorrectly() {
        assertEquals(100, ViewerControls.textZoom(100, 100));
        assertEquals(85, ViewerControls.textZoom(100, 50));
        assertEquals(150, ViewerControls.textZoom(100, 200));
        assertEquals(138, ViewerControls.textZoom(110, 125));

        // Non-positive baseline zoom is guarded to at least 1.
        assertEquals(1, ViewerControls.textZoom(0, 100));
        assertEquals(1, ViewerControls.textZoom(-100, 85));
        assertEquals(2, ViewerControls.textZoom(1, 150));
    }

    @Test
    public void safePaddingAppliesAllInsetsWindowedAndOnlyBottomInFullscreen() {
        assertArrayEquals(
                new int[]{14, 28, 16, 44},
                ViewerControls.safePadding(4, 8, 6, 12, 10, 20, 10, 32, false));

        // Negative insets never shrink base padding.
        assertArrayEquals(
                new int[]{4, 8, 6, 12},
                ViewerControls.safePadding(4, 8, 6, 12, -5, -10, -2, -8, false));

        // Fullscreen ignores left/top/right insets and keeps only positive bottom (IME) inset.
        assertArrayEquals(
                new int[]{4, 8, 6, 300},
                ViewerControls.safePadding(4, 8, 6, 12, 24, 48, 24, 288, true));
        assertArrayEquals(
                new int[]{4, 8, 6, 12},
                ViewerControls.safePadding(4, 8, 6, 12, 24, 48, 24, -12, true));
    }

    @Test
    public void backCallbackHelpersHandleNullInputsSafely() {
        assertNull(ViewerControls.registerBackCallback(null, () -> {}));
        assertNull(ViewerControls.registerBackCallback(null, null));
        ViewerControls.unregisterBackCallback(null, new Object());
        ViewerControls.unregisterBackCallback(null, null);
    }
}
