package today.developing.id.launchpad;

import org.junit.Test;

import java.util.Arrays;
import java.util.Collections;
import java.util.List;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

/**
 * Pure-JVM regression suite for {@link DocumentSelection} covering image-accept
 * MIME classification, token normalization, single/multi-select bounds, atomic
 * all-readable collection, and readable-prefix partial accounting.
 */
public final class DocumentSelection0046zTest {

    @Test
    public void imageAcceptAndMimeClassificationDistinguishImageOnlyFromMixed() {
        assertTrue(DocumentSelection.isImageAccept("image/*"));
        assertTrue(DocumentSelection.isImageAccept(" IMAGE/PNG "));
        assertTrue(DocumentSelection.isImageAccept(".webp"));
        assertTrue(DocumentSelection.isImageAccept(".JPEG"));
        assertFalse(DocumentSelection.isImageAccept("application/pdf"));
        assertFalse(DocumentSelection.isImageAccept(null));
        assertFalse(DocumentSelection.isImageAccept(""));

        assertEquals(DocumentSelection.MIME_IMAGE,
                DocumentSelection.mimeType(new String[]{"image/png, .jpg", ".avif"}));
        assertTrue(DocumentSelection.isImageOnly(new String[]{"image/png", ".webp"}));

        assertEquals(DocumentSelection.MIME_ANY,
                DocumentSelection.mimeType(new String[]{"image/png", "application/json"}));
        assertEquals(DocumentSelection.MIME_ANY,
                DocumentSelection.mimeType(null));
        assertEquals(DocumentSelection.MIME_ANY,
                DocumentSelection.mimeType(new String[0]));
        assertEquals(DocumentSelection.MIME_ANY,
                DocumentSelection.mimeType(new String[]{"image/png", null}));
    }

    @Test
    public void normalizeAcceptTokensDeduplicatesAndIgnoresBlankEntries() {
        List<String> tokens = DocumentSelection.normalizeAcceptTokens(
                new String[]{" image/png , , .jpg ", null, "image/png", "  "});
        assertEquals(Arrays.asList("image/png", ".jpg"), tokens);
        assertTrue(DocumentSelection.hasNormalizedImageOnly(
                new String[]{" image/png , , .jpg ", null}));
        assertTrue(DocumentSelection.hasAnyImageAccept(new String[]{"application/pdf", ".png"}));
        assertTrue(DocumentSelection.hasImageAccept(new String[]{"application/pdf", ".png"}));
        assertTrue(DocumentSelection.hasAnyAcceptToken(new String[]{"text/plain"}));
        assertFalse(DocumentSelection.hasAnyAcceptToken(new String[]{" , ", null}));
    }

    @Test
    public void boundsClampAndExcessCountRespectSingleAndMultiLimits() {
        assertEquals(1, DocumentSelection.maxCount(false));
        assertEquals(DocumentSelection.LIMIT, DocumentSelection.maxCount(true));

        assertTrue(DocumentSelection.isWithinBounds(false, 1));
        assertFalse(DocumentSelection.isWithinBounds(false, 0));
        assertFalse(DocumentSelection.isWithinBounds(false, 2));
        assertTrue(DocumentSelection.isWithinBounds(true, DocumentSelection.LIMIT));
        assertFalse(DocumentSelection.isWithinBounds(true, DocumentSelection.LIMIT + 1));

        assertEquals(0, DocumentSelection.clampCount(true, -5));
        assertEquals(1, DocumentSelection.clampCount(false, 10));
        assertEquals(DocumentSelection.LIMIT, DocumentSelection.clampCount(true, DocumentSelection.LIMIT + 25));

        assertEquals(0, DocumentSelection.excessCount(true, -1));
        assertEquals(0, DocumentSelection.excessCount(false, 1));
        assertEquals(3, DocumentSelection.excessCount(false, 4));
        assertEquals(10, DocumentSelection.excessCount(true, DocumentSelection.LIMIT + 10));
    }

    @Test
    public void collectIsAtomicAndDeduplicatesReadableItems() {
        final String[] items = {"u1", "u2", "u1"};
        List<String> result = DocumentSelection.collect(true, items.length, i -> items[i], s -> true);
        assertEquals(Arrays.asList("u1", "u2"), result);

        // Any unreadable item fails closed to an empty list.
        List<String> rejected = DocumentSelection.collect(
                true, items.length, i -> items[i], s -> !"u2".equals(s));
        assertEquals(Collections.<String>emptyList(), rejected);

        // Out-of-bounds single selection fails closed.
        assertEquals(Collections.<String>emptyList(),
                DocumentSelection.collect(false, 2, i -> items[i], s -> true));
    }

    @Test
    public void readablePrefixAndCountersReportMixedGrantsAccurately() {
        final String[] items = {"a", null, "b", "blocked", "a"};
        List<String> prefix = DocumentSelection.collectReadablePrefix(
                true, items.length, i -> items[i], s -> !"blocked".equals(s));
        assertEquals(Arrays.asList("a", "b"), prefix);
        assertEquals(2, DocumentSelection.countReadable(
                true, items.length, i -> items[i], s -> !"blocked".equals(s)));
        assertEquals(2, DocumentSelection.countUnreadable(
                true, items.length, i -> items[i], s -> !"blocked".equals(s)));
        assertFalse(DocumentSelection.allReadable(
                true, items.length, i -> items[i], s -> !"blocked".equals(s)));
        assertTrue(DocumentSelection.allReadable(
                true, 2, i -> i == 0 ? "x" : "y", s -> true));
    }
}
