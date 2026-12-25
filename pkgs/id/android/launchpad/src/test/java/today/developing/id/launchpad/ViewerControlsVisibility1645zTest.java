package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

public final class ViewerControlsVisibility1645zTest {

    @Test
    public void stripFragmentDocumentUrlAndHasFragmentHandleFragmentsAndNulls() {
        assertTrue(ViewerControlsVisibility.START_FULL);
        assertNull(ViewerControlsVisibility.stripFragment(null));
        assertNull(ViewerControlsVisibility.documentUrl(null));
        assertFalse(ViewerControlsVisibility.hasFragment(null));

        String bare = "https://id.developing.today/try/player/?app=snake";
        String withHash = bare + "#settings";
        String emptyHash = bare + "#";

        assertEquals(bare, ViewerControlsVisibility.stripFragment(bare));
        assertEquals(bare, ViewerControlsVisibility.stripFragment(withHash));
        assertEquals(bare, ViewerControlsVisibility.stripFragment(emptyHash));
        assertEquals(bare, ViewerControlsVisibility.documentUrl(withHash));

        assertFalse(ViewerControlsVisibility.hasFragment(bare));
        assertTrue(ViewerControlsVisibility.hasFragment(withHash));
        assertTrue(ViewerControlsVisibility.hasFragment(emptyHash));
    }

    @Test
    public void sameDocumentAndNewPageDistinguishFragmentNavigationsFromPageChanges() {
        String a = "https://id.developing.today/page?id=1";
        String aFrag1 = a + "#top";
        String aFrag2 = a + "#section-2";
        String b = "https://id.developing.today/page?id=2";

        // Null inputs are neither sameDocument nor newPage.
        assertFalse(ViewerControlsVisibility.newPage(null, a));
        assertFalse(ViewerControlsVisibility.newPage(a, null));
        assertFalse(ViewerControlsVisibility.sameDocument(null, a));
        assertFalse(ViewerControlsVisibility.sameDocument(a, null));
        assertFalse(ViewerControlsVisibility.isSameDocument(null, a));
        assertFalse(ViewerControlsVisibility.isSameDocument(a, null));

        // Reload and fragment-only navigation stay on the same document.
        assertTrue(ViewerControlsVisibility.sameDocument(a, a));
        assertTrue(ViewerControlsVisibility.isSameDocument(a, aFrag1));
        assertTrue(ViewerControlsVisibility.sameDocument(aFrag1, aFrag2));
        assertFalse(ViewerControlsVisibility.newPage(a, aFrag1));
        assertFalse(ViewerControlsVisibility.newPage(aFrag1, aFrag2));

        // Different query or path is a new page.
        assertTrue(ViewerControlsVisibility.newPage(a, b));
        assertTrue(ViewerControlsVisibility.newPage(aFrag1, b + "#top"));
        assertFalse(ViewerControlsVisibility.sameDocument(a, b));
        assertFalse(ViewerControlsVisibility.isSameDocument(aFrag1, b));
    }

    @Test
    public void fullScreenTransitionsPreserveRevealedControlsWithinSameDocumentAndResetOnNewPage() {
        String docA = "https://id.developing.today/try/player/?app=reversi";
        String docAFrag = docA + "#rules";
        String docB = "https://id.developing.today/try/player/?app=go9";

        // Revealed controls (currentlyFull == false) stay revealed on reload or fragment change.
        assertFalse(ViewerControlsVisibility.shouldResetToFull(docA, docA, false));
        assertFalse(ViewerControlsVisibility.shouldResetToFull(docA, docAFrag, false));
        assertFalse(ViewerControlsVisibility.nextFullScreenState(false, docA, docAFrag));

        // Navigating to a new document resets back to START_FULL (true).
        assertTrue(ViewerControlsVisibility.shouldResetToFull(docA, docB, false));
        assertTrue(ViewerControlsVisibility.nextFullScreenState(false, docA, docB));

        // Already full stays full regardless of navigation.
        assertTrue(ViewerControlsVisibility.shouldResetToFull(docA, docAFrag, true));
        assertTrue(ViewerControlsVisibility.shouldResetToFull(docA, docB, true));
        assertTrue(ViewerControlsVisibility.nextFullScreenState(true, docA, docAFrag));
        assertTrue(ViewerControlsVisibility.nextFullScreenState(true, docA, null));
    }
}
