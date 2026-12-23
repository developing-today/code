package today.developing.id.launchpad;

import org.junit.Test;
import static org.junit.Assert.*;

/** Navigation oracle: entering a document uses the preference. Reload,
 * fragment changes and rotation preserve Back's windowed choice. */
public final class ViewerControlsVisibilityTest {
    @Test public void firstRunIsImmersiveByDefaultWithExplicitOptOut() {
        assertTrue(ViewerControls.initialFull(null, ViewerControlsVisibility.START_FULL));
        assertFalse(ViewerControls.initialFull(null, false));
        assertFalse(ViewerControls.initialFull(false, ViewerControlsVisibility.START_FULL));
    }

    @Test public void everyDistinctDocumentGetsAnIndependentFullscreenChoice() {
        String[] urls = {"/try/store/", "/try/player/?app=chess", "/try/live/races/?game=windward",
                "/try/player/?app=pacifism", "/try/super/", "/try/player/?app=irc"};
        for (String from : urls) {
            for (String to : urls) {
                assertEquals(!from.equals(to), ViewerControlsVisibility.newPage(from, to));
                assertEquals(!from.equals(to), ViewerControlsVisibility.newPage(from + "#a", to + "#b"));
            }
            assertFalse(ViewerControlsVisibility.newPage(from, null));
            assertFalse(ViewerControlsVisibility.newPage(null, from));
        }
    }
}
