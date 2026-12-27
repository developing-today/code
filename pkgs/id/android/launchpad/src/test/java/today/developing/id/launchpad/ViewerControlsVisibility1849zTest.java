package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/** Pure-JVM JUnit 4 tests for {@link ViewerControlsVisibility} fragment and fullscreen rules. */
public final class ViewerControlsVisibility1849zTest {

    @Test
    public void stripFragmentDocumentUrlAndHasFragment() {
        String base = CatalogRouting.ORIGIN + "/try/pages/doc.html";
        String withFrag = base + "#section-2";

        assertEquals(base, ViewerControlsVisibility.stripFragment(withFrag));
        assertEquals(base, ViewerControlsVisibility.stripFragment(base));
        assertNull(ViewerControlsVisibility.stripFragment(null));

        assertEquals(base, ViewerControlsVisibility.documentUrl(withFrag));
        assertNull(ViewerControlsVisibility.documentUrl(null));

        assertTrue(ViewerControlsVisibility.hasFragment(withFrag));
        assertTrue(ViewerControlsVisibility.hasFragment(base + "#"));
        assertFalse(ViewerControlsVisibility.hasFragment(base));
        assertFalse(ViewerControlsVisibility.hasFragment(null));
    }

    @Test
    public void sameDocumentAndNewPageDistinguishFragmentNavFromDocumentChange() {
        String pageA = CatalogRouting.ORIGIN + "/try/pages/a.html";
        String pageAFrag = pageA + "#top";
        String pageAOtherFrag = pageA + "#footer";
        String pageB = CatalogRouting.ORIGIN + "/try/pages/b.html";

        assertTrue(ViewerControlsVisibility.sameDocument(pageA, pageA));
        assertTrue(ViewerControlsVisibility.sameDocument(pageA, pageAFrag));
        assertTrue(ViewerControlsVisibility.isSameDocument(pageAFrag, pageAOtherFrag));
        assertFalse(ViewerControlsVisibility.newPage(pageAFrag, pageAOtherFrag));

        assertTrue(ViewerControlsVisibility.newPage(pageA, pageB));
        assertFalse(ViewerControlsVisibility.sameDocument(pageA, pageB));
        assertFalse(ViewerControlsVisibility.isSameDocument(pageA, pageB));

        assertFalse(ViewerControlsVisibility.newPage(null, pageA));
        assertFalse(ViewerControlsVisibility.newPage(pageA, null));
        assertFalse(ViewerControlsVisibility.sameDocument(null, pageA));
    }

    @Test
    public void fullscreenStatePersistsAcrossReloadOrFragmentAndResetsOnNewPage() {
        String pageA = CatalogRouting.ORIGIN + "/try/pages/a.html";
        String pageAFrag = pageA + "#heading";
        String pageB = CatalogRouting.ORIGIN + "/try/pages/b.html";

        assertTrue(ViewerControlsVisibility.START_FULL);

        // Revealed controls (currentlyFull == false) stay revealed on reload or fragment change.
        assertFalse(ViewerControlsVisibility.shouldResetToFull(pageA, pageA, false));
        assertFalse(ViewerControlsVisibility.shouldResetToFull(pageA, pageAFrag, false));
        assertFalse(ViewerControlsVisibility.nextFullScreenState(false, pageA, pageAFrag));

        // Navigating to a new document resets to full edge-to-edge mode.
        assertTrue(ViewerControlsVisibility.shouldResetToFull(pageA, pageB, false));
        assertTrue(ViewerControlsVisibility.nextFullScreenState(false, pageA, pageB));

        // Already-full mode remains full across all transitions.
        assertTrue(ViewerControlsVisibility.shouldResetToFull(pageA, pageAFrag, true));
        assertTrue(ViewerControlsVisibility.nextFullScreenState(true, pageA, pageAFrag));
    }
}
