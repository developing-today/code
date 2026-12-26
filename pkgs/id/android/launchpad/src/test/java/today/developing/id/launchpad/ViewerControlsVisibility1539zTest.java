package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/**
 * Pure-JVM JUnit 4 unit tests for {@link ViewerControlsVisibility} edge-to-edge toolbar state
 * across reloads, in-page fragment changes, and document transitions (Refs #5199).
 */
public final class ViewerControlsVisibility1539zTest {

    private static final String PAGE_A = "https://id-launchpad.developing-today.workers.dev/try/super/";
    private static final String PAGE_A_FRAG = PAGE_A + "#section-2";
    private static final String PAGE_B = "https://id-launchpad.developing-today.workers.dev/try/store/";

    @Test
    public void fragmentStrippingAndDocumentUrlHandleNullAndHashFragments() {
        assertTrue(ViewerControlsVisibility.START_FULL);
        assertNull(ViewerControlsVisibility.stripFragment(null));
        assertNull(ViewerControlsVisibility.documentUrl(null));
        assertFalse(ViewerControlsVisibility.hasFragment(null));
        assertFalse(ViewerControlsVisibility.hasFragment(PAGE_A));
        assertTrue(ViewerControlsVisibility.hasFragment(PAGE_A_FRAG));
        assertTrue(ViewerControlsVisibility.hasFragment(PAGE_A + "#"));

        assertEquals(PAGE_A, ViewerControlsVisibility.stripFragment(PAGE_A));
        assertEquals(PAGE_A, ViewerControlsVisibility.stripFragment(PAGE_A_FRAG));
        assertEquals(PAGE_A, ViewerControlsVisibility.documentUrl(PAGE_A_FRAG));
        assertEquals(PAGE_A, ViewerControlsVisibility.stripFragment(PAGE_A + "#a#b"));
    }

    @Test
    public void newPageAndSameDocumentPredicatesIgnoreInPageFragments() {
        assertFalse(ViewerControlsVisibility.newPage(PAGE_A, PAGE_A));
        assertFalse(ViewerControlsVisibility.newPage(PAGE_A, PAGE_A_FRAG));
        assertFalse(ViewerControlsVisibility.newPage(PAGE_A_FRAG, PAGE_A + "#other"));
        assertTrue(ViewerControlsVisibility.newPage(PAGE_A, PAGE_B));
        assertTrue(ViewerControlsVisibility.newPage(PAGE_A_FRAG, PAGE_B + "#section-2"));

        assertTrue(ViewerControlsVisibility.sameDocument(PAGE_A, PAGE_A_FRAG));
        assertTrue(ViewerControlsVisibility.isSameDocument(PAGE_A, PAGE_A_FRAG));
        assertFalse(ViewerControlsVisibility.sameDocument(PAGE_A, PAGE_B));
        assertFalse(ViewerControlsVisibility.isSameDocument(PAGE_A, PAGE_B));

        // Null inputs return false for both predicates without throwing.
        assertFalse(ViewerControlsVisibility.newPage(null, PAGE_A));
        assertFalse(ViewerControlsVisibility.newPage(PAGE_A, null));
        assertFalse(ViewerControlsVisibility.sameDocument(null, PAGE_A));
        assertFalse(ViewerControlsVisibility.isSameDocument(PAGE_A, null));
    }

    @Test
    public void fullScreenStatePreservesRevealedToolbarOnSameDocumentAndResetsOnNewPage() {
        // Revealed toolbar (currentlyFull = false) stays revealed across reload or fragment nav.
        assertFalse(ViewerControlsVisibility.shouldResetToFull(PAGE_A, PAGE_A, false));
        assertFalse(ViewerControlsVisibility.shouldResetToFull(PAGE_A, PAGE_A_FRAG, false));
        assertFalse(ViewerControlsVisibility.nextFullScreenState(false, PAGE_A, PAGE_A_FRAG));

        // Navigating to a new document resets to full edge-to-edge mode.
        assertTrue(ViewerControlsVisibility.shouldResetToFull(PAGE_A, PAGE_B, false));
        assertTrue(ViewerControlsVisibility.nextFullScreenState(false, PAGE_A, PAGE_B));

        // Already full-screen stays full-screen on both same-document and new-page transitions.
        assertTrue(ViewerControlsVisibility.shouldResetToFull(PAGE_A, PAGE_A_FRAG, true));
        assertTrue(ViewerControlsVisibility.nextFullScreenState(true, PAGE_A, PAGE_A_FRAG));
        assertTrue(ViewerControlsVisibility.nextFullScreenState(true, PAGE_A, PAGE_B));
    }
}
