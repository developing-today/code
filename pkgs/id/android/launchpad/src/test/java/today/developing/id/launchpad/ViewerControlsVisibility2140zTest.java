package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

public final class ViewerControlsVisibility2140zTest {
    @Test
    public void fragmentStrippingAndDetectionHandleEdgeCases() {
        assertTrue(ViewerControlsVisibility.START_FULL);
        assertNull(ViewerControlsVisibility.stripFragment(null));
        assertNull(ViewerControlsVisibility.documentUrl(null));
        assertFalse(ViewerControlsVisibility.hasFragment(null));

        String base = "https://developing.today/try/super/index.html?mode=1";
        assertEquals(base, ViewerControlsVisibility.stripFragment(base));
        assertEquals(base, ViewerControlsVisibility.documentUrl(base));
        assertFalse(ViewerControlsVisibility.hasFragment(base));

        assertEquals(base, ViewerControlsVisibility.stripFragment(base + "#section"));
        assertEquals(base, ViewerControlsVisibility.documentUrl(base + "#a#b"));
        assertEquals(base, ViewerControlsVisibility.stripFragment(base + "#"));
        assertTrue(ViewerControlsVisibility.hasFragment(base + "#section"));
        assertTrue(ViewerControlsVisibility.hasFragment(base + "#"));
    }

    @Test
    public void sameDocumentAndNewPageRespectNullFragmentAndQueryBoundaries() {
        String docA = "https://developing.today/try/super/index.html";
        String docAHash = docA + "#top";
        String docAOtherHash = docA + "#bottom";
        String docAQuery = docA + "?v=2";
        String docB = "https://developing.today/try/pages/";

        assertFalse(ViewerControlsVisibility.newPage(null, docA));
        assertFalse(ViewerControlsVisibility.newPage(docA, null));
        assertFalse(ViewerControlsVisibility.sameDocument(null, docA));
        assertFalse(ViewerControlsVisibility.isSameDocument(docA, null));

        assertTrue(ViewerControlsVisibility.sameDocument(docA, docA));
        assertTrue(ViewerControlsVisibility.sameDocument(docA, docAHash));
        assertTrue(ViewerControlsVisibility.isSameDocument(docAHash, docAOtherHash));
        assertFalse(ViewerControlsVisibility.newPage(docAHash, docAOtherHash));

        assertTrue(ViewerControlsVisibility.newPage(docA, docAQuery));
        assertFalse(ViewerControlsVisibility.sameDocument(docA, docAQuery));
        assertTrue(ViewerControlsVisibility.newPage(docAHash, docB));
    }

    @Test
    public void fullScreenTransitionsPreserveRevealedControlsWithinSameDocument() {
        String docA = "https://developing.today/try/super/index.html";
        String docAHash = docA + "#panel";
        String docB = "https://developing.today/try/pages/";

        // Revealed controls (currentlyFull=false) stay revealed on reload or hash change.
        assertFalse(ViewerControlsVisibility.shouldResetToFull(docA, docA, false));
        assertFalse(ViewerControlsVisibility.shouldResetToFull(docA, docAHash, false));
        assertFalse(ViewerControlsVisibility.nextFullScreenState(false, docA, docAHash));

        // Navigating to a new document resets back to full edge-to-edge mode.
        assertTrue(ViewerControlsVisibility.shouldResetToFull(docA, docB, false));
        assertTrue(ViewerControlsVisibility.nextFullScreenState(false, docA, docB));

        // Already full mode stays full across both same-document and new-document navigations.
        assertTrue(ViewerControlsVisibility.shouldResetToFull(docA, docAHash, true));
        assertTrue(ViewerControlsVisibility.nextFullScreenState(true, docA, docAHash));
        assertTrue(ViewerControlsVisibility.nextFullScreenState(true, docA, docB));
    }
}
