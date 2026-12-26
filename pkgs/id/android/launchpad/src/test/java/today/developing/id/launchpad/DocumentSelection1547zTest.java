package today.developing.id.launchpad;

import org.junit.Test;

import java.util.Arrays;
import java.util.Collections;
import java.util.List;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

public final class DocumentSelection1547zTest {

    @Test
    public void constantsAndBoundsHelpersCoverSingleAndMultipleModes() {
        assertEquals(500, DocumentSelection.LIMIT);
        assertEquals("*/*", DocumentSelection.MIME_ANY);
        assertEquals("image/*", DocumentSelection.MIME_IMAGE);

        assertEquals(1, DocumentSelection.maxCount(false));
        assertEquals(DocumentSelection.LIMIT, DocumentSelection.maxCount(true));

        assertFalse(DocumentSelection.isWithinBounds(false, 0));
        assertTrue(DocumentSelection.isWithinBounds(false, 1));
        assertFalse(DocumentSelection.isWithinBounds(false, 2));
        assertFalse(DocumentSelection.isWithinBounds(true, -1));
        assertFalse(DocumentSelection.isWithinBounds(true, 0));
        assertTrue(DocumentSelection.isWithinBounds(true, 1));
        assertTrue(DocumentSelection.isWithinBounds(true, DocumentSelection.LIMIT));
        assertFalse(DocumentSelection.isWithinBounds(true, DocumentSelection.LIMIT + 1));

        assertEquals(0, DocumentSelection.clampCount(false, -3));
        assertEquals(0, DocumentSelection.clampCount(false, 0));
        assertEquals(1, DocumentSelection.clampCount(false, 4));
        assertEquals(DocumentSelection.LIMIT, DocumentSelection.clampCount(true, DocumentSelection.LIMIT + 25));

        assertEquals(0, DocumentSelection.excessCount(false, -1));
        assertEquals(0, DocumentSelection.excessCount(false, 1));
        assertEquals(3, DocumentSelection.excessCount(false, 4));
        assertEquals(0, DocumentSelection.excessCount(true, DocumentSelection.LIMIT));
        assertEquals(7, DocumentSelection.excessCount(true, DocumentSelection.LIMIT + 7));
    }

    @Test
    public void imageAcceptClassificationRecognizesMimeTypesAndExtensions() {
        assertTrue(DocumentSelection.isImageAccept("image/*"));
        assertTrue(DocumentSelection.isImageAccept("  IMAGE/PNG "));
        assertTrue(DocumentSelection.isImageAccept("image/svg+xml"));
        assertTrue(DocumentSelection.isImageAccept(".png"));
        assertTrue(DocumentSelection.isImageAccept(".jpg"));
        assertTrue(DocumentSelection.isImageAccept(".JPEG"));
        assertTrue(DocumentSelection.isImageAccept(".gif"));
        assertTrue(DocumentSelection.isImageAccept(".webp"));
        assertTrue(DocumentSelection.isImageAccept(".avif"));

        assertFalse(DocumentSelection.isImageAccept(null));
        assertFalse(DocumentSelection.isImageAccept(""));
        assertFalse(DocumentSelection.isImageAccept("   "));
        assertFalse(DocumentSelection.isImageAccept("application/pdf"));
        assertFalse(DocumentSelection.isImageAccept("text/plain"));
        assertFalse(DocumentSelection.isImageAccept(".roc"));
        assertFalse(DocumentSelection.isImageAccept("*/*"));
    }

    @Test
    public void normalizeAcceptTokensDeduplicatesTrimsAndReturnsUnmodifiableList() {
        assertEquals(Collections.emptyList(), DocumentSelection.normalizeAcceptTokens(null));
        assertEquals(Collections.emptyList(), DocumentSelection.normalizeAcceptTokens(new String[0]));

        List<String> tokens = DocumentSelection.normalizeAcceptTokens(new String[]{
                null,
                " image/png , .jpg , ",
                "image/png, .webp",
                "   "
        });
        assertEquals(Arrays.asList("image/png", ".jpg", ".webp"), tokens);

        try {
            tokens.add(".gif");
            fail("Expected unmodifiable list from normalizeAcceptTokens");
        } catch (UnsupportedOperationException expected) {
            // expected
        }
    }

    @Test
    public void mimeTypeVsNormalizedMimeTypeHandlesStrictAndSparseInputs() {
        assertEquals(DocumentSelection.MIME_ANY, DocumentSelection.mimeType(null));
        assertEquals(DocumentSelection.MIME_ANY, DocumentSelection.mimeType(new String[0]));
        assertEquals(DocumentSelection.MIME_ANY, DocumentSelection.mimeType(new String[]{"image/png", null}));
        assertEquals(DocumentSelection.MIME_IMAGE, DocumentSelection.mimeType(new String[]{"image/png,.jpg", ".avif"}));
        assertTrue(DocumentSelection.isImageOnly(new String[]{"image/png", ".webp"}));

        // Trailing comma produces an empty token; strict mimeType falls back to */*, normalized ignores blanks.
        String[] trailingComma = new String[]{"image/png, .jpg, "};
        assertEquals(DocumentSelection.MIME_ANY, DocumentSelection.mimeType(trailingComma));
        assertFalse(DocumentSelection.isImageOnly(trailingComma));
        assertEquals(DocumentSelection.MIME_IMAGE, DocumentSelection.normalizedMimeType(trailingComma));
        assertTrue(DocumentSelection.hasNormalizedImageOnly(trailingComma));

        // Mixed image + non-image falls back to */* in both modes, while hasAnyImageAccept stays true.
        String[] mixed = new String[]{"image/png, application/pdf"};
        assertEquals(DocumentSelection.MIME_ANY, DocumentSelection.mimeType(mixed));
        assertEquals(DocumentSelection.MIME_ANY, DocumentSelection.normalizedMimeType(mixed));
        assertFalse(DocumentSelection.hasNormalizedImageOnly(mixed));
        assertTrue(DocumentSelection.hasAnyImageAccept(mixed));
        assertTrue(DocumentSelection.hasImageAccept(mixed));
        assertTrue(DocumentSelection.hasAnyAcceptToken(mixed));

        assertFalse(DocumentSelection.hasAnyAcceptToken(new String[]{" , "}));
        assertFalse(DocumentSelection.hasAnyImageAccept(new String[]{"text/plain"}));
        assertFalse(DocumentSelection.hasImageAccept(new String[]{"text/plain"}));
    }

    @Test
    public void collectEnforcesAllOrNothingReadabilityAndPreservesOrder() {
        List<String> items = Arrays.asList("doc-a", "doc-b", "doc-a", "doc-c");
        List<String> collected = DocumentSelection.collect(true, items.size(), items::get, s -> true);
        assertEquals(Arrays.asList("doc-a", "doc-b", "doc-c"), collected);

        try {
            collected.add("doc-d");
            fail("Expected unmodifiable list from collect");
        } catch (UnsupportedOperationException expected) {
            // expected
        }

        // Any single unreadable or null item fails the entire selection.
        assertEquals(
                Collections.emptyList(),
                DocumentSelection.collect(true, items.size(), items::get, s -> !"doc-b".equals(s))
        );
        assertEquals(
                Collections.emptyList(),
                DocumentSelection.collect(true, 2, i -> i == 0 ? "ok" : null, s -> true)
        );
        // Out of bounds for single selection or null callbacks.
        assertEquals(Collections.emptyList(), DocumentSelection.collect(false, 2, items::get, s -> true));
        assertEquals(Collections.emptyList(), DocumentSelection.collect(true, 1, null, s -> true));
        assertEquals(Collections.emptyList(), DocumentSelection.collect(true, 1, items::get, null));
    }

    @Test
    public void readablePrefixAndCountHelpersClampAndSkipUnreadableEntries() {
        List<String> items = Arrays.asList("a", null, "b", "c", "b");

        assertEquals(
                Arrays.asList("a", "c"),
                DocumentSelection.collectReadablePrefix(true, items.size(), items::get, s -> !"b".equals(s))
        );
        assertEquals(
                Collections.singletonList("a"),
                DocumentSelection.collectReadablePrefix(false, items.size(), items::get, s -> true)
        );
        assertEquals(3, DocumentSelection.countUnreadable(true, items.size(), items::get, s -> !"b".equals(s)));
        assertEquals(2, DocumentSelection.countReadable(true, items.size(), items::get, s -> !"b".equals(s)));
        assertEquals(0, DocumentSelection.countUnreadable(false, 0, items::get, s -> true));
        assertEquals(0, DocumentSelection.countUnreadable(true, 2, null, s -> true));

        assertTrue(DocumentSelection.allReadable(false, 1, items::get, s -> true));
        assertFalse(DocumentSelection.allReadable(false, 2, items::get, s -> true));
        assertFalse(DocumentSelection.allReadable(true, items.size(), items::get, s -> true));
        assertTrue(DocumentSelection.allReadable(true, 2, i -> "ok-" + i, s -> true));
        assertFalse(DocumentSelection.allReadable(true, 1, null, s -> true));
    }
}
