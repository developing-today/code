package today.developing.id.launchpad;

import org.junit.Test;

import java.util.Arrays;
import java.util.Collections;
import java.util.List;

import static org.junit.Assert.*;

public class DocumentSelection2344zTest {
    @Test
    public void classifiesImageOnlyVersusMixedAcceptFilters() {
        assertTrue(DocumentSelection.isImageAccept("image/png"));
        assertTrue(DocumentSelection.isImageAccept("  .WEBP "));
        assertTrue(DocumentSelection.isImageAccept("IMAGE/*"));
        assertFalse(DocumentSelection.isImageAccept("application/pdf"));
        assertFalse(DocumentSelection.isImageAccept(null));

        assertEquals(DocumentSelection.MIME_IMAGE,
                DocumentSelection.mimeType(new String[]{"image/png, .jpg", ".avif"}));
        assertTrue(DocumentSelection.isImageOnly(new String[]{"image/jpeg", ".gif"}));
        assertEquals(DocumentSelection.MIME_ANY,
                DocumentSelection.mimeType(new String[]{"image/png", "application/json"}));
        assertEquals(DocumentSelection.MIME_ANY, DocumentSelection.mimeType(null));
        assertEquals(DocumentSelection.MIME_ANY, DocumentSelection.mimeType(new String[]{}));

        // Normalized variant ignores blank/comma-only entries.
        assertEquals(Arrays.asList("image/png", ".webp"),
                DocumentSelection.normalizeAcceptTokens(new String[]{" image/png , , .webp ", null, "image/png"}));
        assertTrue(DocumentSelection.hasNormalizedImageOnly(new String[]{"image/png, , .webp"}));
        assertTrue(DocumentSelection.hasAnyImageAccept(new String[]{"application/pdf, .png"}));
        assertTrue(DocumentSelection.hasImageAccept(new String[]{".jpg"}));
        assertTrue(DocumentSelection.hasAnyAcceptToken(new String[]{"text/plain"}));
        assertFalse(DocumentSelection.hasAnyAcceptToken(new String[]{" , "}));
    }

    @Test
    public void boundsClampingAndExcessCountRespectSingleVsMultiple() {
        assertEquals(1, DocumentSelection.maxCount(false));
        assertEquals(DocumentSelection.LIMIT, DocumentSelection.maxCount(true));

        assertTrue(DocumentSelection.isWithinBounds(false, 1));
        assertFalse(DocumentSelection.isWithinBounds(false, 0));
        assertFalse(DocumentSelection.isWithinBounds(false, 2));
        assertTrue(DocumentSelection.isWithinBounds(true, DocumentSelection.LIMIT));
        assertFalse(DocumentSelection.isWithinBounds(true, DocumentSelection.LIMIT + 1));

        assertEquals(0, DocumentSelection.clampCount(true, -3));
        assertEquals(1, DocumentSelection.clampCount(false, 5));
        assertEquals(DocumentSelection.LIMIT, DocumentSelection.clampCount(true, DocumentSelection.LIMIT + 25));

        assertEquals(0, DocumentSelection.excessCount(false, 0));
        assertEquals(4, DocumentSelection.excessCount(false, 5));
        assertEquals(25, DocumentSelection.excessCount(true, DocumentSelection.LIMIT + 25));
    }

    @Test
    public void collectIsAllOrNothingWhileReadablePrefixKeepsValidOrderedItems() {
        List<String> items = Arrays.asList("doc-1", "doc-2", "doc-1", "blocked");
        List<String> strict = DocumentSelection.collect(true, items.size(), items::get, s -> !s.equals("blocked"));
        assertEquals(Collections.emptyList(), strict);

        List<String> strictOk = DocumentSelection.collect(true, 3, items::get, s -> !s.equals("blocked"));
        assertEquals(Arrays.asList("doc-1", "doc-2"), strictOk);

        List<String> prefix = DocumentSelection.collectReadablePrefix(
                true, items.size(), items::get, s -> !s.equals("blocked"));
        assertEquals(Arrays.asList("doc-1", "doc-2"), prefix);

        assertEquals(1, DocumentSelection.countUnreadable(true, items.size(), items::get, s -> !s.equals("blocked")));
        assertEquals(2, DocumentSelection.countReadable(true, items.size(), items::get, s -> !s.equals("blocked")));
        assertFalse(DocumentSelection.allReadable(true, items.size(), items::get, s -> !s.equals("blocked")));
        assertTrue(DocumentSelection.allReadable(true, 3, items::get, s -> !s.equals("blocked")));
    }
}
