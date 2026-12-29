package today.developing.id.launchpad;

import java.util.Arrays;
import java.util.Collections;
import java.util.List;
import org.junit.Test;
import static org.junit.Assert.*;

public final class DocumentSelection0449zTest {
    @Test
    public void imageAcceptAndNormalizedMimeTypeHandleMixedAndEmptyInputs() {
        assertTrue(DocumentSelection.isImageAccept("image/*"));
        assertTrue(DocumentSelection.isImageAccept(" IMAGE/PNG "));
        assertTrue(DocumentSelection.isImageAccept(".webp"));
        assertFalse(DocumentSelection.isImageAccept("application/pdf"));
        assertFalse(DocumentSelection.isImageAccept(null));

        String[] imageWithBlanks = {" image/png , , .jpg ", "  .avif "};
        assertEquals(Arrays.asList("image/png", ".jpg", ".avif"),
                DocumentSelection.normalizeAcceptTokens(imageWithBlanks));
        assertEquals(DocumentSelection.MIME_ANY, DocumentSelection.mimeType(imageWithBlanks));
        assertEquals(DocumentSelection.MIME_IMAGE, DocumentSelection.normalizedMimeType(imageWithBlanks));
        assertTrue(DocumentSelection.hasNormalizedImageOnly(imageWithBlanks));
        assertTrue(DocumentSelection.hasAnyImageAccept(imageWithBlanks));
        assertTrue(DocumentSelection.hasImageAccept(imageWithBlanks));
        assertTrue(DocumentSelection.hasAnyAcceptToken(imageWithBlanks));

        String[] mixed = {"image/png", "text/plain"};
        assertEquals(DocumentSelection.MIME_ANY, DocumentSelection.normalizedMimeType(mixed));
        assertFalse(DocumentSelection.isImageOnly(mixed));
        assertTrue(DocumentSelection.hasAnyImageAccept(mixed));
        assertFalse(DocumentSelection.hasAnyAcceptToken(new String[]{" , "}));
    }

    @Test
    public void boundsClampingAndExcessCountRespectSingleVsMultiple() {
        assertEquals(1, DocumentSelection.maxCount(false));
        assertEquals(DocumentSelection.LIMIT, DocumentSelection.maxCount(true));
        assertFalse(DocumentSelection.isWithinBounds(false, 0));
        assertTrue(DocumentSelection.isWithinBounds(false, 1));
        assertFalse(DocumentSelection.isWithinBounds(false, 2));
        assertTrue(DocumentSelection.isWithinBounds(true, DocumentSelection.LIMIT));
        assertFalse(DocumentSelection.isWithinBounds(true, DocumentSelection.LIMIT + 1));

        assertEquals(0, DocumentSelection.clampCount(true, -5));
        assertEquals(1, DocumentSelection.clampCount(false, 4));
        assertEquals(DocumentSelection.LIMIT, DocumentSelection.clampCount(true, DocumentSelection.LIMIT + 20));
        assertEquals(0, DocumentSelection.excessCount(true, -1));
        assertEquals(3, DocumentSelection.excessCount(false, 4));
        assertEquals(20, DocumentSelection.excessCount(true, DocumentSelection.LIMIT + 20));
    }

    @Test
    public void collectAllOrNothingVsReadablePrefixAndCounts() {
        List<String> items = Arrays.asList("a", "b", "a", "bad");
        assertEquals(Collections.emptyList(),
                DocumentSelection.collect(true, items.size(), items::get, s -> !"bad".equals(s)));
        assertEquals(Arrays.asList("a", "b"),
                DocumentSelection.collect(true, 3, items::get, s -> true));
        assertEquals(Arrays.asList("a", "b"),
                DocumentSelection.collectReadablePrefix(true, items.size(), items::get, s -> !"bad".equals(s)));
        assertEquals(1, DocumentSelection.countUnreadable(true, items.size(), items::get, s -> !"bad".equals(s)));
        assertEquals(2, DocumentSelection.countReadable(true, items.size(), items::get, s -> !"bad".equals(s)));
        assertFalse(DocumentSelection.allReadable(true, items.size(), items::get, s -> !"bad".equals(s)));
        assertTrue(DocumentSelection.allReadable(true, 3, items::get, s -> !"bad".equals(s)));
    }
}
