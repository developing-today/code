package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

public final class ViewerControlsVisibility0732zTest {

    @Test
    public void stripFragmentAndDocumentUrlHandleFragmentsAndNulls() {
        assertTrue(ViewerControlsVisibility.START_FULL);
        assertNull(ViewerControlsVisibility.stripFragment(null));
        assertNull(ViewerControlsVisibility.documentUrl(null));
        assertFalse(ViewerControlsVisibility.hasFragment(null));

        String plain = "https://id-launchpad.developing-today.workers.dev/try/player/?app=demo";
        assertEquals(plain, ViewerControlsVisibility.stripFragment(plain));
        assertEquals(plain, ViewerControlsVisibility.documentUrl(plain));
        assertFalse(ViewerControlsVisibility.hasFragment(plain));

        assertEquals(plain, ViewerControlsVisibility.stripFragment(plain + "#section-2"));
        assertEquals(plain, ViewerControlsVisibility.documentUrl(plain + "#"));
        assertTrue(ViewerControlsVisibility.hasFragment(plain + "#section-2"));
        assertTrue(ViewerControlsVisibility.hasFragment(plain + "#"));
    }

    @Test
    public void sameDocumentAndNewPageDistinguishFragmentChangesFromNavigations() {
        String docA = "https://id-launchpad.developing-today.workers.dev/try/player/?app=a";
        String docB = "https://id-launchpad.developing-today.workers.dev/try/player/?app=b";

        assertFalse(ViewerControlsVisibility.newPage(null, docA));
        assertFalse(ViewerControlsVisibility.newPage(docA, null));
        assertFalse(ViewerControlsVisibility.sameDocument(null, docA));
        assertFalse(ViewerControlsVisibility.isSameDocument(docA, null));

        assertTrue(ViewerControlsVisibility.sameDocument(docA, docA));
        assertTrue(ViewerControlsVisibility.sameDocument(docA + "#top", docA + "#bottom"));
        assertTrue(ViewerControlsVisibility.isSameDocument(docA, docA + "#hash"));
        assertFalse(ViewerControlsVisibility.newPage(docA + "#top", docA + "#bottom"));

        assertTrue(ViewerControlsVisibility.newPage(docA, docB));
        assertTrue(ViewerControlsVisibility.newPage(docA + "#same", docB + "#same"));
        assertFalse(ViewerControlsVisibility.sameDocument(docA, docB));
        assertFalse(ViewerControlsVisibility.isSameDocument(docA, docB));
    }

    @Test
    public void fullScreenTransitionsPreserveRevealedControlsOnReloadAndResetOnNewPage() {
        String docA = "https://id-launchpad.developing-today.workers.dev/try/player/?app=a";
        String docB = "https://id-launchpad.developing-today.workers.dev/try/player/?app=b";

        assertTrue(ViewerControlsVisibility.shouldResetToFull(docA, docA + "#next", true));
        assertFalse(ViewerControlsVisibility.shouldResetToFull(docA, docA + "#next", false));
        assertTrue(ViewerControlsVisibility.shouldResetToFull(docA, docB, false));

        assertFalse(ViewerControlsVisibility.nextFullScreenState(false, docA, docA + "#hash"));
        assertTrue(ViewerControlsVisibility.nextFullScreenState(true, docA, docA + "#hash"));
        assertTrue(ViewerControlsVisibility.nextFullScreenState(false, docA, docB));
        assertFalse(ViewerControlsVisibility.nextFullScreenState(false, null, docB));
    }
}
