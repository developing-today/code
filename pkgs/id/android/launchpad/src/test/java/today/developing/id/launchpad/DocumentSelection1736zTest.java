package today.developing.id.launchpad;

import org.junit.Test;
import java.util.Arrays;
import java.util.List;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

public final class DocumentSelection1736zTest {
    @Test public void hasAnyImageAcceptDistinguishesMixedAndNonImageLists() {
        assertFalse(DocumentSelection.hasAnyImageAccept(null));
        assertFalse(DocumentSelection.hasAnyImageAccept(new String[0]));
        assertFalse(DocumentSelection.hasAnyImageAccept(new String[]{"application/pdf, .txt"}));
        assertTrue(DocumentSelection.hasAnyImageAccept(new String[]{"application/zip", "image/png"}));
        assertTrue(DocumentSelection.hasAnyImageAccept(new String[]{".webp, application/json"}));
    }

    @Test public void allReadableMatchesCollectGrantAndBoundsContract() {
        List<String> items = Arrays.asList("a", "b", "c");
        assertTrue(DocumentSelection.allReadable(true, 3, items::get, s -> true));
        assertFalse(DocumentSelection.allReadable(false, 2, items::get, s -> true));
        assertFalse(DocumentSelection.allReadable(true, 0, items::get, s -> true));
        assertFalse(DocumentSelection.allReadable(true, 3, items::get, s -> !"b".equals(s)));
        assertFalse(DocumentSelection.allReadable(true, 1, null, s -> true));
        assertFalse(DocumentSelection.allReadable(true, 1, items::get, null));
    }

    @Test public void countReadableDeduplicatesAndClampsToBounds() {
        List<String> items = Arrays.asList("u1", "u2", "u1", null, "u3");
        assertEquals(2, DocumentSelection.countReadable(true, items.size(), items::get, s -> !"u3".equals(s)));
        assertEquals(1, DocumentSelection.countReadable(false, items.size(), items::get, s -> true));
        assertEquals(0, DocumentSelection.countReadable(true, 0, items::get, s -> true));
    }
}
