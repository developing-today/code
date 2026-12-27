package today.developing.id.launchpad;

import org.junit.Test;

import java.util.Arrays;
import java.util.Collections;
import java.util.List;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

public final class DocumentSelection0732zTest {

    @Test
    public void boundsClampingAndExcessCountRespectSingleVsMultipleLimits() {
        assertEquals(500, DocumentSelection.LIMIT);
        assertEquals(1, DocumentSelection.maxCount(false));
        assertEquals(500, DocumentSelection.maxCount(true));

        assertFalse(DocumentSelection.isWithinBounds(false, 0));
        assertTrue(DocumentSelection.isWithinBounds(false, 1));
        assertFalse(DocumentSelection.isWithinBounds(false, 2));
        assertTrue(DocumentSelection.isWithinBounds(true, 500));
        assertFalse(DocumentSelection.isWithinBounds(true, 501));

        assertEquals(0, DocumentSelection.clampCount(true, -5));
        assertEquals(0, DocumentSelection.clampCount(true, 0));
        assertEquals(1, DocumentSelection.clampCount(false, 10));
        assertEquals(500, DocumentSelection.clampCount(true, 750));

        assertEquals(0, DocumentSelection.excessCount(false, -1));
        assertEquals(0, DocumentSelection.excessCount(false, 1));
        assertEquals(4, DocumentSelection.excessCount(false, 5));
        assertEquals(25, DocumentSelection.excessCount(true, 525));
    }

    @Test
    public void acceptTokenNormalizationAndMimeTypeClassificationHandleEdgeCases() {
        assertTrue(DocumentSelection.isImageAccept("image/*"));
        assertTrue(DocumentSelection.isImageAccept(" IMAGE/PNG "));
        assertTrue(DocumentSelection.isImageAccept("image/svg+xml"));
        assertTrue(DocumentSelection.isImageAccept(".jpg"));
        assertTrue(DocumentSelection.isImageAccept(".JPEG"));
        assertTrue(DocumentSelection.isImageAccept(".webp"));
        assertTrue(DocumentSelection.isImageAccept(".avif"));
        assertFalse(DocumentSelection.isImageAccept(null));
        assertFalse(DocumentSelection.isImageAccept(""));
        assertFalse(DocumentSelection.isImageAccept("application/pdf"));
        assertFalse(DocumentSelection.isImageAccept(".txt"));

        List<String> tokens = DocumentSelection.normalizeAcceptTokens(
                new String[]{" image/png , .jpg ", null, "", ".jpg, image/webp"});
        assertEquals(Arrays.asList("image/png", ".jpg", "image/webp"), tokens);
        try {
            tokens.add(".gif");
            fail("Expected UnsupportedOperationException for unmodifiable token list");
        } catch (UnsupportedOperationException expected) {
            // expected
        }

        assertEquals(DocumentSelection.MIME_ANY, DocumentSelection.mimeType(null));
        assertEquals(DocumentSelection.MIME_ANY, DocumentSelection.mimeType(new String[0]));
        assertEquals(DocumentSelection.MIME_IMAGE, DocumentSelection.mimeType(new String[]{"image/png,.webp"}));
        assertTrue(DocumentSelection.isImageOnly(new String[]{"image/*"}));
        assertFalse(DocumentSelection.isImageOnly(new String[]{"image/png,application/pdf"}));

        // Trailing empty comma segment fails strict mimeType but is ignored by normalizedMimeType.
        String[] trailingComma = new String[]{"image/png,"};
        assertEquals(DocumentSelection.MIME_ANY, DocumentSelection.mimeType(trailingComma));
        assertEquals(DocumentSelection.MIME_IMAGE, DocumentSelection.normalizedMimeType(trailingComma));
        assertTrue(DocumentSelection.hasNormalizedImageOnly(trailingComma));

        String[] mixed = new String[]{"application/json", ".png"};
        assertTrue(DocumentSelection.hasAnyAcceptToken(mixed));
        assertTrue(DocumentSelection.hasAnyImageAccept(mixed));
        assertTrue(DocumentSelection.hasImageAccept(mixed));
        assertFalse(DocumentSelection.hasNormalizedImageOnly(mixed));
        assertFalse(DocumentSelection.hasAnyAcceptToken(new String[]{" , "}));
    }

    @Test
    public void collectAndReadablePrefixEnforceAllOrNothingAndDeduplication() {
        List<String> items = Arrays.asList("u1", "u2", "u1", "bad");

        List<String> allGood = DocumentSelection.collect(true, 3, items::get, s -> !s.equals("bad"));
        assertEquals(Arrays.asList("u1", "u2"), allGood);
        try {
            allGood.add("u3");
            fail("Expected UnsupportedOperationException for unmodifiable collect result");
        } catch (UnsupportedOperationException expected) {
            // expected
        }

        assertEquals(
                Collections.emptyList(),
                DocumentSelection.collect(true, 4, items::get, s -> !s.equals("bad")));
        assertEquals(
                Collections.emptyList(),
                DocumentSelection.collect(false, 2, items::get, s -> true));
        assertEquals(
                Collections.emptyList(),
                DocumentSelection.collect(true, 2, null, s -> true));

        List<String> prefix = DocumentSelection.collectReadablePrefix(
                true, 4, items::get, s -> !s.equals("bad"));
        assertEquals(Arrays.asList("u1", "u2"), prefix);
        assertEquals(2, DocumentSelection.countReadable(true, 4, items::get, s -> !s.equals("bad")));
        assertEquals(1, DocumentSelection.countUnreadable(true, 4, items::get, s -> !s.equals("bad")));
        assertFalse(DocumentSelection.allReadable(true, 4, items::get, s -> !s.equals("bad")));
        assertTrue(DocumentSelection.allReadable(true, 3, items::get, s -> !s.equals("bad")));
    }
}
