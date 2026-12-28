package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.*;

public class ViewerControlsVisibility0048zTest {
    @Test
    public void stripsFragmentsAndClassifiesSameVsNewDocument() {
        assertTrue(ViewerControlsVisibility.START_FULL);
        assertNull(ViewerControlsVisibility.stripFragment(null));
        assertNull(ViewerControlsVisibility.documentUrl(null));
        assertFalse(ViewerControlsVisibility.hasFragment(null));

        String base = "https://developing.today/try/player/?app=demo";
        String fragA = base + "#section-1";
        String fragB = base + "#section-2";
        String other = "https://developing.today/try/player/?app=other";

        assertEquals(base, ViewerControlsVisibility.stripFragment(base));
        assertEquals(base, ViewerControlsVisibility.stripFragment(fragA));
        assertEquals(base, ViewerControlsVisibility.documentUrl(fragB));
        assertFalse(ViewerControlsVisibility.hasFragment(base));
        assertTrue(ViewerControlsVisibility.hasFragment(fragA));

        assertTrue(ViewerControlsVisibility.sameDocument(base, fragA));
        assertTrue(ViewerControlsVisibility.sameDocument(fragA, fragB));
        assertTrue(ViewerControlsVisibility.isSameDocument(fragA, fragB));
        assertFalse(ViewerControlsVisibility.newPage(fragA, fragB));

        assertTrue(ViewerControlsVisibility.newPage(fragA, other));
        assertFalse(ViewerControlsVisibility.sameDocument(fragA, other));
        assertFalse(ViewerControlsVisibility.isSameDocument(fragA, other));

        // Null inputs are never classified as either sameDocument or newPage.
        assertFalse(ViewerControlsVisibility.newPage(null, base));
        assertFalse(ViewerControlsVisibility.newPage(base, null));
        assertFalse(ViewerControlsVisibility.sameDocument(null, base));
        assertFalse(ViewerControlsVisibility.isSameDocument(base, null));
    }

    @Test
    public void preservesRevealedControlsAcrossReloadOrFragmentAndResetsOnNewPage() {
        String pageA = "https://developing.today/try/super/a";
        String pageAFrag = pageA + "#top";
        String pageB = "https://developing.today/try/super/b";

        // Revealed controls (currentlyFull = false) persist on reload and fragment jump.
        assertFalse(ViewerControlsVisibility.shouldResetToFull(pageA, pageA, false));
        assertFalse(ViewerControlsVisibility.shouldResetToFull(pageA, pageAFrag, false));
        assertFalse(ViewerControlsVisibility.nextFullScreenState(false, pageA, pageAFrag));

        // Navigating to a different document resets to full edge-to-edge mode.
        assertTrue(ViewerControlsVisibility.shouldResetToFull(pageA, pageB, false));
        assertTrue(ViewerControlsVisibility.nextFullScreenState(false, pageA, pageB));

        // Already full stays full regardless of fragment or page change.
        assertTrue(ViewerControlsVisibility.shouldResetToFull(pageA, pageAFrag, true));
        assertTrue(ViewerControlsVisibility.nextFullScreenState(true, pageA, pageAFrag));
        assertTrue(ViewerControlsVisibility.nextFullScreenState(true, pageA, pageB));
    }
}
