package today.developing.id.launchpad;

import org.junit.Test;

import java.util.Arrays;
import java.util.Collections;
import java.util.List;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

/**
 * Pure-JVM JUnit 4 unit tests for {@link DocumentSelection} MIME normalization,
 * bounded count guards, fail-closed read-grant collection, and partial prefix scans (Refs #5199).
 */
public final class DocumentSelection1644zTest {

    @Test
    public void mimeNormalizationDistinguishesImageOnlyFromMixedImports() {
        assertEquals(500, DocumentSelection.LIMIT);
        assertTrue(DocumentSelection.isImageAccept("image/*"));
        assertTrue(DocumentSelection.isImageAccept(" IMAGE/WEBP "));
        assertTrue(DocumentSelection.isImageAccept(".png"));
        assertTrue(DocumentSelection.isImageAccept(".JPEG"));
        assertTrue(DocumentSelection.isImageAccept(".avif"));
        assertFalse(DocumentSelection.isImageAccept("application/pdf"));
        assertFalse(DocumentSelection.isImageAccept(".json"));
        assertFalse(DocumentSelection.isImageAccept(null));

        assertEquals(DocumentSelection.MIME_ANY, DocumentSelection.mimeType(null));
        assertEquals(DocumentSelection.MIME_ANY, DocumentSelection.mimeType(new String[0]));
        assertEquals(DocumentSelection.MIME_IMAGE, DocumentSelection.mimeType(new String[] {"image/png,.webp"}));
        assertTrue(DocumentSelection.isImageOnly(new String[] {"image/png", ".jpg"}));
        assertFalse(DocumentSelection.isImageOnly(new String[] {"image/png", "application/zip"}));

        assertEquals(
                Arrays.asList("image/png", ".webp"),
                DocumentSelection.normalizeAcceptTokens(new String[] {" image/png , , .webp ", "image/png", null}));
        assertEquals(
                DocumentSelection.MIME_IMAGE,
                DocumentSelection.normalizedMimeType(new String[] {" image/png , , .webp "}));
        assertTrue(DocumentSelection.hasNormalizedImageOnly(new String[] {"image/png, .gif"}));
        assertTrue(DocumentSelection.hasAnyImageAccept(new String[] {"application/json", ".png"}));
        assertTrue(DocumentSelection.hasImageAccept(new String[] {"application/json", ".png"}));
        assertTrue(DocumentSelection.hasAnyAcceptToken(new String[] {"application/json"}));
        assertFalse(DocumentSelection.hasAnyAcceptToken(new String[] {" , ", null}));
    }

    @Test
    public void countBoundsClampAndExcessEnforceSingleAndMultipleLimits() {
        assertEquals(1, DocumentSelection.maxCount(false));
        assertEquals(DocumentSelection.LIMIT, DocumentSelection.maxCount(true));

        assertFalse(DocumentSelection.isWithinBounds(false, 0));
        assertTrue(DocumentSelection.isWithinBounds(false, 1));
        assertFalse(DocumentSelection.isWithinBounds(false, 2));
        assertTrue(DocumentSelection.isWithinBounds(true, DocumentSelection.LIMIT));
        assertFalse(DocumentSelection.isWithinBounds(true, DocumentSelection.LIMIT + 1));

        assertEquals(0, DocumentSelection.clampCount(true, -5));
        assertEquals(1, DocumentSelection.clampCount(false, 10));
        assertEquals(DocumentSelection.LIMIT, DocumentSelection.clampCount(true, 999));

        assertEquals(0, DocumentSelection.excessCount(true, -1));
        assertEquals(0, DocumentSelection.excessCount(false, 1));
        assertEquals(4, DocumentSelection.excessCount(false, 5));
        assertEquals(12, DocumentSelection.excessCount(true, DocumentSelection.LIMIT + 12));
    }

    @Test
    public void collectFailsClosedOnAnyUnreadableItemWhilePrefixKeepsReadableOnes() {
        List<String> items = Arrays.asList("doc-a", "doc-b", "doc-a", "blocked");

        // All readable -> deduplicated in encounter order.
        assertEquals(
                Arrays.asList("doc-a", "doc-b"),
                DocumentSelection.collect(true, 3, items::get, s -> !s.equals("blocked")));
        assertTrue(DocumentSelection.allReadable(true, 3, items::get, s -> !s.equals("blocked")));

        // Single unreadable item -> collect fails closed with empty list.
        assertEquals(
                Collections.<String>emptyList(),
                DocumentSelection.collect(true, 4, items::get, s -> !s.equals("blocked")));
        assertFalse(DocumentSelection.allReadable(true, 4, items::get, s -> !s.equals("blocked")));
        assertEquals(1, DocumentSelection.countUnreadable(true, 4, items::get, s -> !s.equals("blocked")));
        assertEquals(2, DocumentSelection.countReadable(true, 4, items::get, s -> !s.equals("blocked")));
        assertEquals(
                Arrays.asList("doc-a", "doc-b"),
                DocumentSelection.collectReadablePrefix(true, 4, items::get, s -> !s.equals("blocked")));
    }
}
