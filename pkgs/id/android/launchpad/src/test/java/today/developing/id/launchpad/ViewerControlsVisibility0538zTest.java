package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

/**
 * Pure-JVM JUnit 4 tests for {@link ViewerControlsVisibility} fragment stripping,
 * same-document vs new-page classification, and edge-to-edge toolbar state transitions
 * (Refs #5199).
 */
public final class ViewerControlsVisibility0538zTest {

    @Test
    public void stripFragmentAndDocumentUrlHandleNullFragmentlessAndMultiHashUrls() {
        assertNull(ViewerControlsVisibility.stripFragment(null));
        assertNull(ViewerControlsVisibility.documentUrl(null));
        assertFalse(ViewerControlsVisibility.hasFragment(null));

        String base = "https://id.developing.today/try/super/index.html";
        assertEquals(base, ViewerControlsVisibility.stripFragment(base));
        assertEquals(base, ViewerControlsVisibility.documentUrl(base));
        assertFalse(ViewerControlsVisibility.hasFragment(base));

        String withFrag = base + "#section-2";
        assertEquals(base, ViewerControlsVisibility.stripFragment(withFrag));
        assertEquals(base, ViewerControlsVisibility.documentUrl(withFrag));
        assertTrue(ViewerControlsVisibility.hasFragment(withFrag));

        String multiHash = base + "#a#b";
        assertEquals(base, ViewerControlsVisibility.stripFragment(multiHash));
        assertTrue(ViewerControlsVisibility.hasFragment(multiHash));
    }

    @Test
    public void newPageAndSameDocumentDistinguishFragmentNavReloadAndCrossPageNav() {
        String pageA = "https://id.developing.today/try/super/index.html";
        String pageAFrag1 = pageA + "#top";
        String pageAFrag2 = pageA + "#bottom";
        String pageAQuery = pageA + "?mode=edit";
        String pageB = "https://id.developing.today/try/graph/index.html";

        // Reload and in-page fragment changes stay on the same document.
        assertFalse(ViewerControlsVisibility.newPage(pageA, pageA));
        assertTrue(ViewerControlsVisibility.sameDocument(pageA, pageA));
        assertTrue(ViewerControlsVisibility.isSameDocument(pageAFrag1, pageAFrag2));
        assertFalse(ViewerControlsVisibility.newPage(pageAFrag1, pageAFrag2));

        // Query-string or path changes represent a new page.
        assertTrue(ViewerControlsVisibility.newPage(pageA, pageAQuery));
        assertFalse(ViewerControlsVisibility.sameDocument(pageA, pageAQuery));
        assertTrue(ViewerControlsVisibility.newPage(pageAFrag1, pageB + "#top"));
        assertFalse(ViewerControlsVisibility.isSameDocument(pageAFrag1, pageB + "#top"));

        // Null inputs fail closed (neither newPage nor sameDocument).
        assertFalse(ViewerControlsVisibility.newPage(null, pageA));
        assertFalse(ViewerControlsVisibility.newPage(pageA, null));
        assertFalse(ViewerControlsVisibility.sameDocument(null, pageA));
        assertFalse(ViewerControlsVisibility.isSameDocument(pageA, null));
    }

    @Test
    public void shouldResetToFullAndNextFullScreenStatePreserveRevealedToolbarAcrossReloads() {
        String pageA = "https://id.developing.today/try/super/index.html";
        String pageAFrag = pageA + "#controls";
        String pageB = "https://id.developing.today/try/player/index.html";

        assertTrue(ViewerControlsVisibility.START_FULL);

        // Already full stays full on reload, fragment change, or new page.
        assertTrue(ViewerControlsVisibility.shouldResetToFull(pageA, pageAFrag, true));
        assertTrue(ViewerControlsVisibility.nextFullScreenState(true, pageA, pageAFrag));
        assertTrue(ViewerControlsVisibility.nextFullScreenState(true, pageA, pageB));

        // Revealed toolbar (currentlyFull == false) stays revealed on reload or fragment change.
        assertFalse(ViewerControlsVisibility.shouldResetToFull(pageA, pageA, false));
        assertFalse(ViewerControlsVisibility.shouldResetToFull(pageA, pageAFrag, false));
        assertFalse(ViewerControlsVisibility.nextFullScreenState(false, pageA, pageAFrag));

        // Navigating to a new page resets back to full edge-to-edge mode.
        assertTrue(ViewerControlsVisibility.shouldResetToFull(pageA, pageB, false));
        assertTrue(ViewerControlsVisibility.nextFullScreenState(false, pageA, pageB));
    }
}
