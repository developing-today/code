package today.developing.id.launchpad;

import org.junit.Test;
import static org.junit.Assert.*;

public final class ViewerControlsVisibility0449zTest {
    @Test
    public void stripFragmentAndDocumentUrlHandleNullAndMultipleHashes() {
        assertNull(ViewerControlsVisibility.stripFragment(null));
        assertNull(ViewerControlsVisibility.documentUrl(null));
        assertEquals("/try/super/", ViewerControlsVisibility.stripFragment("/try/super/"));
        assertEquals("/try/super/", ViewerControlsVisibility.stripFragment("/try/super/#section"));
        assertEquals("/try/super/", ViewerControlsVisibility.documentUrl("/try/super/#a#b"));
        assertEquals("", ViewerControlsVisibility.stripFragment("#only-fragment"));
    }

    @Test
    public void hasFragmentAndSameDocumentNullAndFragmentParity() {
        assertFalse(ViewerControlsVisibility.hasFragment(null));
        assertFalse(ViewerControlsVisibility.hasFragment("/try/player/?app=chess"));
        assertTrue(ViewerControlsVisibility.hasFragment("/try/player/?app=chess#board"));
        assertTrue(ViewerControlsVisibility.hasFragment("#"));

        assertFalse(ViewerControlsVisibility.sameDocument(null, "/try/super/"));
        assertFalse(ViewerControlsVisibility.sameDocument("/try/super/", null));
        assertFalse(ViewerControlsVisibility.isSameDocument(null, null));
        assertTrue(ViewerControlsVisibility.sameDocument("/try/super/#a", "/try/super/#b"));
        assertTrue(ViewerControlsVisibility.isSameDocument("/try/super/", "/try/super/#top"));
        assertFalse(ViewerControlsVisibility.sameDocument("/try/super/", "/try/store/"));
    }

    @Test
    public void shouldResetToFullAndNextFullScreenStatePreserveWindowedModeOnSameDoc() {
        assertTrue(ViewerControlsVisibility.shouldResetToFull("/try/super/", "/try/super/#a", true));
        assertFalse(ViewerControlsVisibility.shouldResetToFull("/try/super/", "/try/super/#a", false));
        assertTrue(ViewerControlsVisibility.shouldResetToFull("/try/super/", "/try/store/", false));

        assertFalse(ViewerControlsVisibility.nextFullScreenState(false, "/try/super/#a", "/try/super/#b"));
        assertTrue(ViewerControlsVisibility.nextFullScreenState(true, "/try/super/#a", "/try/super/#b"));
        assertTrue(ViewerControlsVisibility.nextFullScreenState(false, "/try/super/", "/try/store/"));
        assertFalse(ViewerControlsVisibility.nextFullScreenState(false, "/try/super/", null));
    }
}
