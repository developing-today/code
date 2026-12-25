package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import java.util.Arrays;
import java.util.List;
import org.junit.Test;

public final class DocumentSelection2049zTest {

    @Test
    public void imageAcceptAndMimeTypeNormalizationDistinguishImageOnlyFromMixed() {
        assertTrue(DocumentSelection.isImageAccept("image/*"));
        assertTrue(DocumentSelection.isImageAccept(" IMAGE/WEBP "));
        assertTrue(DocumentSelection.isImageAccept(".jpeg"));
        assertTrue(DocumentSelection.isImageAccept(".avif"));
        assertFalse(DocumentSelection.isImageAccept("application/pdf"));
        assertFalse(DocumentSelection.isImageAccept(".txt"));
        assertFalse(DocumentSelection.isImageAccept(null));

        assertEquals(DocumentSelection.MIME_IMAGE, DocumentSelection.mimeType(new String[]{"image/png", ".jpg, .webp"}));
        assertTrue(DocumentSelection.isImageOnly(new String[]{"image/png,.gif"}));
        assertEquals(DocumentSelection.MIME_ANY, DocumentSelection.mimeType(new String[]{"image/png", "application/pdf"}));
        assertEquals(DocumentSelection.MIME_ANY, DocumentSelection.mimeType(null));

        List<String> normalized = DocumentSelection.normalizeAcceptTokens(new String[]{" image/png , , .webp ", "image/png", null});
        assertEquals(Arrays.asList("image/png", ".webp"), normalized);
        assertEquals(DocumentSelection.MIME_IMAGE, DocumentSelection.normalizedMimeType(new String[]{"image/png, , .webp"}));
        assertTrue(DocumentSelection.hasNormalizedImageOnly(new String[]{"image/png, "}));
        assertTrue(DocumentSelection.hasAnyImageAccept(new String[]{"application/pdf", ".png"}));
        assertTrue(DocumentSelection.hasImageAccept(new String[]{"application/pdf,.avif"}));
        assertTrue(DocumentSelection.hasAnyAcceptToken(new String[]{" , .txt "}));
        assertFalse(DocumentSelection.hasAnyAcceptToken(new String[]{" , "}));
    }

    @Test
    public void boundsClampingAndExcessCountRespectSingleAndMultipleLimits() {
        assertEquals(1, DocumentSelection.maxCount(false));
        assertEquals(DocumentSelection.LIMIT, DocumentSelection.maxCount(true));

        assertTrue(DocumentSelection.isWithinBounds(false, 1));
        assertFalse(DocumentSelection.isWithinBounds(false, 0));
        assertFalse(DocumentSelection.isWithinBounds(false, 2));
        assertTrue(DocumentSelection.isWithinBounds(true, DocumentSelection.LIMIT));
        assertFalse(DocumentSelection.isWithinBounds(true, DocumentSelection.LIMIT + 1));

        assertEquals(0, DocumentSelection.clampCount(true, -5));
        assertEquals(1, DocumentSelection.clampCount(false, 9));
        assertEquals(DocumentSelection.LIMIT, DocumentSelection.clampCount(true, DocumentSelection.LIMIT + 25));
        assertEquals(25, DocumentSelection.excessCount(true, DocumentSelection.LIMIT + 25));
        assertEquals(0, DocumentSelection.excessCount(false, 1));
    }

    @Test
    public void collectIsAllOrNothingWhileReadablePrefixFiltersAndDeduplicates() {
        List<String> items = Arrays.asList("doc-a", "doc-b", "doc-a", "doc-c");
        List<String> strict = DocumentSelection.collect(true, items.size(), items::get, s -> !s.equals("doc-c"));
        assertTrue(strict.isEmpty());

        List<String> strictOk = DocumentSelection.collect(true, 3, items::get, s -> true);
        assertEquals(Arrays.asList("doc-a", "doc-b"), strictOk);

        List<String> prefix = DocumentSelection.collectReadablePrefix(
                true, items.size(), items::get, s -> !s.equals("doc-b"));
        assertEquals(Arrays.asList("doc-a", "doc-c"), prefix);

        assertEquals(1, DocumentSelection.countUnreadable(true, items.size(), items::get, s -> !s.equals("doc-b")));
        assertEquals(2, DocumentSelection.countReadable(true, items.size(), items::get, s -> !s.equals("doc-b")));
        assertFalse(DocumentSelection.allReadable(true, items.size(), items::get, s -> !s.equals("doc-b")));
        assertTrue(DocumentSelection.allReadable(true, 3, items::get, s -> true));
    }
}
