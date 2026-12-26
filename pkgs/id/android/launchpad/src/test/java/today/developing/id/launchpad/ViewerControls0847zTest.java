package today.developing.id.launchpad;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

public final class ViewerControls0847zTest {

    @Test
    public void initialFullPrefersSavedFlagOverStartFullPreference() {
        assertTrue(ViewerControls.initialFull(Boolean.TRUE, false));
        assertFalse(ViewerControls.initialFull(Boolean.FALSE, true));
        assertTrue(ViewerControls.initialFull(null, true));
        assertFalse(ViewerControls.initialFull(null, false));
    }

    @Test
    public void textScaleClampingAndProgressConversionsRoundTrip() {
        assertEquals(85, ViewerControls.MIN_TEXT_SCALE);
        assertEquals(150, ViewerControls.MAX_TEXT_SCALE);
        assertEquals(100, ViewerControls.DEFAULT_TEXT_SCALE);
        assertEquals(5, ViewerControls.TEXT_SCALE_STEP);
        assertEquals(13, ViewerControls.TEXT_SCALE_MAX_PROGRESS);

        assertEquals(85, ViewerControls.clampTextScale(10));
        assertEquals(100, ViewerControls.clampTextScale(100));
        assertEquals(150, ViewerControls.clampTextScale(250));

        assertEquals(0, ViewerControls.textScaleProgress(50));
        assertEquals(3, ViewerControls.textScaleProgress(100));
        assertEquals(13, ViewerControls.textScaleProgress(200));

        assertEquals(85, ViewerControls.progressToTextScale(-5));
        assertEquals(100, ViewerControls.progressToTextScale(3));
        assertEquals(150, ViewerControls.progressToTextScale(99));

        for (int p = 0; p <= ViewerControls.TEXT_SCALE_MAX_PROGRESS; p++) {
            int scale = ViewerControls.progressToTextScale(p);
            assertEquals(p, ViewerControls.textScaleProgress(scale));
        }
    }

    @Test
    public void textZoomEnforcesPositiveBaselineAndClampedScale() {
        assertEquals(100, ViewerControls.textZoom(100, 100));
        assertEquals(85, ViewerControls.textZoom(100, 10));
        assertEquals(150, ViewerControls.textZoom(100, 300));
        assertEquals(1, ViewerControls.textZoom(0, 85));
        assertEquals(1, ViewerControls.textZoom(-20, 100));
        assertEquals(180, ViewerControls.textZoom(120, 150));
    }

    @Test
    public void safePaddingHandlesWindowedFullscreenAndNegativeInsets() {
        int[] windowed = ViewerControls.safePadding(4, 8, 12, 16, 10, 20, 30, 40, false);
        assertArrayEquals(new int[]{14, 28, 42, 56}, windowed);

        int[] fullscreen = ViewerControls.safePadding(4, 8, 12, 16, 10, 20, 30, 40, true);
        assertArrayEquals(new int[]{4, 8, 12, 56}, fullscreen);

        int[] negativeInsets = ViewerControls.safePadding(4, 8, 12, 16, -5, -10, -15, -20, false);
        assertArrayEquals(new int[]{4, 8, 12, 16}, negativeInsets);

        int[] fullscreenNegIme = ViewerControls.safePadding(4, 8, 12, 16, 10, 20, 30, -20, true);
        assertArrayEquals(new int[]{4, 8, 12, 16}, fullscreenNegIme);
    }

    @Test
    public void backCallbackRegistrationHelpersAreNullSafe() {
        assertNull(ViewerControls.registerBackCallback(null, () -> {}));
        ViewerControls.unregisterBackCallback(null, null);
        ViewerControls.unregisterBackCallback(null, new Object());
    }
}
