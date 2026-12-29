package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/**
 * Pure-JVM regression suite for {@link ViewerControls} pure state, text-scaling,
 * edge-to-edge safe-padding, and predictive-back null-safety invariants.
 */
public final class ViewerControls2354zTest {

    @Test
    public void initialFullPrioritizesSavedInstanceStateOverPreference() {
        assertTrue(ViewerControls.initialFull(Boolean.TRUE, false));
        assertTrue(ViewerControls.initialFull(Boolean.TRUE, true));
        assertFalse(ViewerControls.initialFull(Boolean.FALSE, true));
        assertFalse(ViewerControls.initialFull(Boolean.FALSE, false));
        assertTrue(ViewerControls.initialFull(null, true));
        assertFalse(ViewerControls.initialFull(null, false));
    }

    @Test
    public void textScaleStepProgressIsMonotonicAndRoundTripsEveryStep() {
        int previousScale = Integer.MIN_VALUE;
        for (int step = 0; step <= ViewerControls.TEXT_SCALE_MAX_PROGRESS; step++) {
            int scale = ViewerControls.progressToTextScale(step);
            assertTrue("Expected strictly increasing scale at step " + step, scale > previousScale);
            assertEquals(step, ViewerControls.textScaleProgress(scale));
            assertEquals(scale, ViewerControls.clampTextScale(scale));
            previousScale = scale;
        }
        assertEquals(ViewerControls.MIN_TEXT_SCALE, ViewerControls.progressToTextScale(0));
        assertEquals(ViewerControls.MAX_TEXT_SCALE,
                ViewerControls.progressToTextScale(ViewerControls.TEXT_SCALE_MAX_PROGRESS));
    }

    @Test
    public void textScaleProgressFloorsNonStepValuesWithinRange() {
        assertEquals(0, ViewerControls.textScaleProgress(85));
        assertEquals(0, ViewerControls.textScaleProgress(89));
        assertEquals(1, ViewerControls.textScaleProgress(90));
        assertEquals(3, ViewerControls.textScaleProgress(100));
        assertEquals(3, ViewerControls.textScaleProgress(104));
        assertEquals(ViewerControls.TEXT_SCALE_MAX_PROGRESS, ViewerControls.textScaleProgress(150));
        assertEquals(ViewerControls.TEXT_SCALE_MAX_PROGRESS, ViewerControls.textScaleProgress(Integer.MAX_VALUE));
        assertEquals(0, ViewerControls.textScaleProgress(Integer.MIN_VALUE));
    }

    @Test
    public void textZoomRespectsFloorAndScalesAcrossBaselines() {
        assertEquals(1, ViewerControls.textZoom(0, 85));
        // Floor the baseline at 1, then round the scaled result.
        assertEquals(1, ViewerControls.textZoom(-50, 100));
        assertEquals(2, ViewerControls.textZoom(-50, 150));
        assertEquals(85, ViewerControls.textZoom(100, 10));
        assertEquals(150, ViewerControls.textZoom(100, 500));
        assertEquals(106, ViewerControls.textZoom(125, 85));
        assertEquals(188, ViewerControls.textZoom(125, 150));
        assertEquals(200, ViewerControls.textZoom(200, 100));
    }

    @Test
    public void safePaddingAppliesOnlyBottomImeInFullscreenAndAllEdgesWindowed() {
        assertArrayEquals(new int[]{10, 20, 30, 40},
                ViewerControls.safePadding(10, 20, 30, 40, 12, 24, 12, 0, true));
        assertArrayEquals(new int[]{10, 20, 30, 340},
                ViewerControls.safePadding(10, 20, 30, 40, 12, 24, 12, 300, true));
        assertArrayEquals(new int[]{10, 20, 30, 40},
                ViewerControls.safePadding(10, 20, 30, 40, 12, 24, 12, -50, true));

        assertArrayEquals(new int[]{22, 44, 42, 340},
                ViewerControls.safePadding(10, 20, 30, 40, 12, 24, 12, 300, false));
        assertArrayEquals(new int[]{10, 20, 30, 40},
                ViewerControls.safePadding(10, 20, 30, 40, -1, -2, -3, -4, false));
    }

    @Test
    public void backCallbackHelpersHandleNullArgumentsSafely() {
        assertNull(ViewerControls.registerBackCallback(null, new Runnable() {
            @Override
            public void run() {}
        }));
        assertNull(ViewerControls.registerBackCallback(null, null));
        ViewerControls.unregisterBackCallback(null, null);
        ViewerControls.unregisterBackCallback(null, new Object());
    }
}
