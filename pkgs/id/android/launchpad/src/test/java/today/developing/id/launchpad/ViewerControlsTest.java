package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.*;

/** Oracle for #25996: a recreated player's saved fullscreen flag, not the
 * start-full preference, decides the restored immersive state. */
public class ViewerControlsTest {
    @Test public void savedFullscreenRestoresImmersiveEvenWithoutThePreference() {
        assertTrue(ViewerControls.initialFull(Boolean.TRUE, false));
    }

    @Test public void savedWindowedRestoresChromeEvenWithThePreference() {
        assertFalse(ViewerControls.initialFull(Boolean.FALSE, true));
    }

    @Test public void noSavedStateFallsBackToThePreference() {
        assertTrue(ViewerControls.initialFull(null, true));
        assertFalse(ViewerControls.initialFull(null, false));
    }

    @Test public void textScaleAndZoomClampCorruptedPreferences() {
        assertEquals(85, ViewerControls.clampTextScale(-100));
        assertEquals(85, ViewerControls.clampTextScale(0));
        assertEquals(100, ViewerControls.clampTextScale(100));
        assertEquals(150, ViewerControls.clampTextScale(400));

        assertEquals(100, ViewerControls.textZoom(100, 100));
        assertEquals(85, ViewerControls.textZoom(100, 10));
        assertEquals(150, ViewerControls.textZoom(100, 999));
        assertEquals(1, ViewerControls.textZoom(0, 85));
    }

    @Test public void safePaddingAppliesImeOnlyInFullscreenAndClampsNegativeInsets() {
        assertArrayEquals(new int[]{4, 6, 8, 250},
                ViewerControls.safePadding(4, 6, 8, 10, 16, 24, 12, 240, true));
        assertArrayEquals(new int[]{20, 30, 20, 250},
                ViewerControls.safePadding(4, 6, 8, 10, 16, 24, 12, 240, false));
        assertArrayEquals(new int[]{4, 6, 8, 10},
                ViewerControls.safePadding(4, 6, 8, 10, -5, -10, -3, -20, false));
    }
}
