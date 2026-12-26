package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

public final class ViewerControlsVisibility1236zTest {

    @Test
    public void stripFragmentDocumentUrlAndHasFragmentHandleEdgeCases() {
        assertTrue(ViewerControlsVisibility.START_FULL);
        assertNull(ViewerControlsVisibility.stripFragment(null));
        assertNull(ViewerControlsVisibility.documentUrl(null));
        assertFalse(ViewerControlsVisibility.hasFragment(null));

        String plain = "https://id.developing.today/try/chess?mode=daily";
        assertEquals(plain, ViewerControlsVisibility.stripFragment(plain));
        assertEquals(plain, ViewerControlsVisibility.documentUrl(plain));
        assertFalse(ViewerControlsVisibility.hasFragment(plain));

        String withMultiHash = plain + "#board#cell-4";
        assertEquals(plain, ViewerControlsVisibility.stripFragment(withMultiHash));
        assertEquals(plain, ViewerControlsVisibility.documentUrl(withMultiHash));
        assertTrue(ViewerControlsVisibility.hasFragment(withMultiHash));

        assertEquals("", ViewerControlsVisibility.stripFragment("#only-fragment"));
        assertTrue(ViewerControlsVisibility.hasFragment("#only-fragment"));
        assertEquals(plain, ViewerControlsVisibility.stripFragment(plain + "#"));
        assertTrue(ViewerControlsVisibility.hasFragment(plain + "#"));
    }

    @Test
    public void sameDocumentAndNewPageDistinguishFragmentsFromQueryChangesAndNulls() {
        String base = "https://id.developing.today/try/chess?mode=1";
        String frag = base + "#turn-2";
        String diffQuery = "https://id.developing.today/try/chess?mode=2";

        assertTrue(ViewerControlsVisibility.sameDocument(base, frag));
        assertTrue(ViewerControlsVisibility.isSameDocument(base, frag));
        assertFalse(ViewerControlsVisibility.newPage(base, frag));

        assertFalse(ViewerControlsVisibility.sameDocument(base, diffQuery));
        assertFalse(ViewerControlsVisibility.isSameDocument(base, diffQuery));
        assertTrue(ViewerControlsVisibility.newPage(base, diffQuery));

        assertFalse(ViewerControlsVisibility.sameDocument(null, base));
        assertFalse(ViewerControlsVisibility.sameDocument(base, null));
        assertFalse(ViewerControlsVisibility.newPage(null, base));
        assertFalse(ViewerControlsVisibility.newPage(base, null));
    }

    @Test
    public void fullScreenTransitionsPreserveRevealedControlsOnlyWithinSameDocument() {
        String docA = "https://id.developing.today/try/a";
        String docAFrag = docA + "#section";
        String docB = "https://id.developing.today/try/b";

        assertFalse(ViewerControlsVisibility.shouldResetToFull(docA, docAFrag, false));
        assertTrue(ViewerControlsVisibility.shouldResetToFull(docA, docAFrag, true));
        assertTrue(ViewerControlsVisibility.shouldResetToFull(docA, docB, false));
        assertTrue(ViewerControlsVisibility.shouldResetToFull(docA, docB, true));

        assertFalse(ViewerControlsVisibility.nextFullScreenState(false, docA, docAFrag));
        assertTrue(ViewerControlsVisibility.nextFullScreenState(true, docA, docAFrag));
        assertTrue(ViewerControlsVisibility.nextFullScreenState(false, docA, docB));
        assertTrue(ViewerControlsVisibility.nextFullScreenState(true, docA, docB));
    }
}
