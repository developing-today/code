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
}
