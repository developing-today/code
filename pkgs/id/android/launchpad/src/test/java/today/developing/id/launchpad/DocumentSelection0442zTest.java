package today.developing.id.launchpad;

import org.junit.Test;

import java.util.Arrays;
import java.util.List;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

/** Pure JVM host unit tests for {@link DocumentSelection} MIME normalization, bounds, and atomic grant collection (Refs #5199). */
public final class DocumentSelection0442zTest {

    @Test
    public void mimeNormalizationAndImagePredicatesHandleMixedAndBlankTokens() {
        assertTrue(DocumentSelection.isImageAccept("image/png"));
        assertTrue(DocumentSelection.isImageAccept("  .JPEG "));
        assertTrue(DocumentSelection.isImageAccept(".avif"));
        assertFalse(DocumentSelection.isImageAccept("application/pdf"));
        assertFalse(DocumentSelection.isImageAccept(null));

        assertEquals(DocumentSelection.MIME_ANY, DocumentSelection.mimeType(null));
        assertEquals(DocumentSelection.MIME_ANY, DocumentSelection.mimeType(new String[0]));
        assertEquals(DocumentSelection.MIME_IMAGE, DocumentSelection.mimeType(new String[]{"image/png, .webp", ".jpg"}));
        assertTrue(DocumentSelection.isImageOnly(new String[]{"image/*"}));
        assertEquals(DocumentSelection.MIME_ANY, DocumentSelection.mimeType(new String[]{"image/png", "application/json"}));

        List<String> normalized = DocumentSelection.normalizeAcceptTokens(
                new String[]{" image/png , , .webp ", null, "image/png", ".jpg"});
        assertEquals(Arrays.asList("image/png", ".webp", ".jpg"), normalized);
        assertEquals(DocumentSelection.MIME_IMAGE, DocumentSelection.normalizedMimeType(
                new String[]{" image/png , , .webp "}));
        assertTrue(DocumentSelection.hasNormalizedImageOnly(new String[]{"image/png", " "}));
        assertTrue(DocumentSelection.hasAnyAcceptToken(new String[]{"application/pdf"}));
        assertFalse(DocumentSelection.hasAnyAcceptToken(new String[]{" , ", null}));
        assertTrue(DocumentSelection.hasAnyImageAccept(new String[]{"application/pdf", ".gif"}));
        assertTrue(DocumentSelection.hasImageAccept(new String[]{"application/pdf", ".gif"}));
        assertFalse(DocumentSelection.hasAnyImageAccept(new String[]{"application/pdf"}));
    }

    @Test
    public void boundsClampingAndExcessCountEnforceSingleAndMultiLimits() {
        assertEquals(1, DocumentSelection.maxCount(false));
        assertEquals(DocumentSelection.LIMIT, DocumentSelection.maxCount(true));

        assertFalse(DocumentSelection.isWithinBounds(false, 0));
        assertTrue(DocumentSelection.isWithinBounds(false, 1));
        assertFalse(DocumentSelection.isWithinBounds(false, 2));
        assertTrue(DocumentSelection.isWithinBounds(true, DocumentSelection.LIMIT));
        assertFalse(DocumentSelection.isWithinBounds(true, DocumentSelection.LIMIT + 1));

        assertEquals(0, DocumentSelection.clampCount(true, -5));
        assertEquals(1, DocumentSelection.clampCount(false, 9));
        assertEquals(DocumentSelection.LIMIT, DocumentSelection.clampCount(true, DocumentSelection.LIMIT + 25));

        assertEquals(0, DocumentSelection.excessCount(false, 0));
        assertEquals(0, DocumentSelection.excessCount(false, 1));
        assertEquals(4, DocumentSelection.excessCount(false, 5));
        assertEquals(12, DocumentSelection.excessCount(true, DocumentSelection.LIMIT + 12));
    }

    @Test
    public void collectIsAllOrNothingWhileReadablePrefixFiltersAndDeduplicates() {
        String[] items = new String[]{"doc-a", "doc-b", "doc-a", "blocked", "doc-c"};

        // Atomic collect rejects entire batch if any element fails readability.
        List<String> atomicFailed = DocumentSelection.collect(
                true, items.length, i -> items[i], s -> !"blocked".equals(s));
        assertTrue(atomicFailed.isEmpty());
        assertFalse(DocumentSelection.allReadable(true, items.length, i -> items[i], s -> !"blocked".equals(s)));
        assertEquals(1, DocumentSelection.countUnreadable(true, items.length, i -> items[i], s -> !"blocked".equals(s)));

        // Readable prefix skips unreadable items and preserves first-seen order without duplicates.
        List<String> prefix = DocumentSelection.collectReadablePrefix(
                true, items.length, i -> items[i], s -> !"blocked".equals(s));
        assertEquals(Arrays.asList("doc-a", "doc-b", "doc-c"), prefix);
        assertEquals(3, DocumentSelection.countReadable(true, items.length, i -> items[i], s -> !"blocked".equals(s)));

        // All readable items succeed atomically and deduplicate in order.
        String[] clean = new String[]{"doc-1", "doc-2", "doc-1"};
        List<String> atomicOk = DocumentSelection.collect(true, clean.length, i -> clean[i], s -> true);
        assertEquals(Arrays.asList("doc-1", "doc-2"), atomicOk);
        assertTrue(DocumentSelection.allReadable(true, clean.length, i -> clean[i], s -> true));
    }
}
