package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.*;

/**
 * Pure JVM regression tests for {@link ViewerControlsVisibility} URL fragment
 * normalization and edge-to-edge full-screen transition rules.
 */
public final class ViewerControlsVisibility0339zTest {

    @Test
    public void fragmentStrippingAndDocumentIdentityHelpers() {
        assertTrue(ViewerControlsVisibility.START_FULL);

        assertNull(ViewerControlsVisibility.stripFragment(null));
        assertNull(ViewerControlsVisibility.documentUrl(null));
        assertFalse(ViewerControlsVisibility.hasFragment(null));
        assertFalse(ViewerControlsVisibility.hasFragment("https://id.developing.today/app"));
        assertTrue(ViewerControlsVisibility.hasFragment("https://id.developing.today/app#section-2"));

        assertEquals(
                "https://id.developing.today/app?v=1",
                ViewerControlsVisibility.stripFragment("https://id.developing.today/app?v=1#top"));
        assertEquals(
                "https://id.developing.today/app?v=1",
                ViewerControlsVisibility.documentUrl("https://id.developing.today/app?v=1#top"));
        assertEquals(
                "https://id.developing.today/app",
                ViewerControlsVisibility.stripFragment("https://id.developing.today/app#"));
    }

    @Test
    public void reloadAndFragmentKeepRevealedControlsWhileNewPageResetsToFull() {
        String base = "https://id.developing.today/try/app-a";
        String frag = "https://id.developing.today/try/app-a#controls";
        String query = "https://id.developing.today/try/app-a?mode=edit";
        String other = "https://id.developing.today/try/app-b";

        // Same document (reload or fragment jump) preserves revealed controls (currentlyFull=false).
        assertFalse(ViewerControlsVisibility.newPage(base, base));
        assertFalse(ViewerControlsVisibility.newPage(base, frag));
        assertTrue(ViewerControlsVisibility.sameDocument(base, frag));
        assertTrue(ViewerControlsVisibility.isSameDocument(base, frag));
        assertFalse(ViewerControlsVisibility.shouldResetToFull(base, frag, false));
        assertTrue(ViewerControlsVisibility.shouldResetToFull(base, frag, true));
        assertFalse(ViewerControlsVisibility.nextFullScreenState(false, base, frag));
        assertTrue(ViewerControlsVisibility.nextFullScreenState(true, base, frag));

        // Different query string or different path counts as a new page and resets to full screen.
        assertTrue(ViewerControlsVisibility.newPage(base, query));
        assertFalse(ViewerControlsVisibility.sameDocument(base, query));
        assertTrue(ViewerControlsVisibility.shouldResetToFull(base, query, false));
        assertTrue(ViewerControlsVisibility.nextFullScreenState(false, base, query));

        assertTrue(ViewerControlsVisibility.newPage(base, other));
        assertFalse(ViewerControlsVisibility.isSameDocument(base, other));
        assertTrue(ViewerControlsVisibility.nextFullScreenState(false, base, other));

        // Null inputs never claim a new page or same document.
        assertFalse(ViewerControlsVisibility.newPage(null, base));
        assertFalse(ViewerControlsVisibility.newPage(base, null));
        assertFalse(ViewerControlsVisibility.sameDocument(null, base));
        assertFalse(ViewerControlsVisibility.isSameDocument(base, null));
        assertFalse(ViewerControlsVisibility.nextFullScreenState(false, null, base));
    }
}
