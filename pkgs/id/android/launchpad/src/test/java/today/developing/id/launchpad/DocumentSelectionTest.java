package today.developing.id.launchpad;

import org.junit.Test;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;
import static org.junit.Assert.*;

public class DocumentSelectionTest {
    @Test public void imageInputsFilterThePickerButMixedPacksKeepAllFiles() {
        assertEquals("image/*", DocumentSelection.mimeType(new String[]{"image/*"}));
        assertEquals("image/*", DocumentSelection.mimeType(new String[]{"image/png, image/jpeg", ".WEBP"}));
        assertEquals("*/*", DocumentSelection.mimeType(new String[]{"image/png", "application/zip"}));
        assertEquals("*/*", DocumentSelection.mimeType(new String[]{""}));
        assertEquals("*/*", DocumentSelection.mimeType(new String[0]));
        assertEquals("*/*", DocumentSelection.mimeType(null));
    }

    @Test public void singleAndMultiRespectTheInputAndPickerOrder() {
        // Oracle: single-select never exposes a second document. In a
        // multi-select the first occurrence of each returned URI wins.
        List<String> items = Arrays.asList("b", "a", "b");
        assertEquals(Collections.singletonList("b"),
                DocumentSelection.collect(false, 1, items::get, ignored -> true));
        assertTrue(DocumentSelection.collect(false, 2, items::get, ignored -> true).isEmpty());
        assertEquals(Arrays.asList("b", "a"),
                DocumentSelection.collect(true, items.size(), items::get, ignored -> true));
    }

    @Test public void oneMissingGrantRejectsTheEntireSelection() {
        // Oracle: a missing or malformed document never produces a partial import.
        for (int bad = 0; bad < 4; bad++) {
            int index = bad;
            assertTrue(DocumentSelection.collect(true, 4, i -> i, i -> i != index).isEmpty());
            assertTrue(DocumentSelection.collect(true, 4, i -> i == index ? null : i, i -> true).isEmpty());
        }
    }

    @Test public void boundsAreCheckedBeforeReadingAnyItem() {
        // Oracle: accept exactly the web import limit and reject larger selections.
        assertEquals(500, DocumentSelection.collect(true, 500, i -> i, i -> true).size());
        for (int n : new int[]{-1, 0, 501, Integer.MAX_VALUE}) {
            assertTrue(DocumentSelection.collect(true, n, i -> { throw new AssertionError(); }, value -> true).isEmpty());
        }
    }

    @Test public void nullCallbacksReturnEmptyWithoutThrowing() {
        assertTrue(DocumentSelection.collect(true, 1, null, value -> true).isEmpty());
        assertTrue(DocumentSelection.collect(true, 1, i -> "uri", null).isEmpty());
        assertEquals(DocumentSelection.MIME_ANY, DocumentSelection.mimeType(new String[]{"image/png", null}));
    }

    @Test public void imageTokenAndBoundsHelpersMatchContract() {
        assertTrue(DocumentSelection.isImageAccept("image/*"));
        assertTrue(DocumentSelection.isImageAccept("  IMAGE/PNG "));
        assertTrue(DocumentSelection.isImageAccept(".jpeg"));
        assertTrue(DocumentSelection.isImageAccept(".AVIF"));
        assertFalse(DocumentSelection.isImageAccept(null));
        assertFalse(DocumentSelection.isImageAccept(""));
        assertFalse(DocumentSelection.isImageAccept("application/pdf"));

        assertEquals(1, DocumentSelection.maxCount(false));
        assertEquals(DocumentSelection.LIMIT, DocumentSelection.maxCount(true));
        assertTrue(DocumentSelection.isWithinBounds(false, 1));
        assertFalse(DocumentSelection.isWithinBounds(false, 0));
        assertFalse(DocumentSelection.isWithinBounds(false, 2));
        assertTrue(DocumentSelection.isWithinBounds(true, DocumentSelection.LIMIT));
        assertFalse(DocumentSelection.isWithinBounds(true, DocumentSelection.LIMIT + 1));
        assertFalse(DocumentSelection.isWithinBounds(true, Integer.MAX_VALUE));
    }

    @Test public void imagePredicateMaxCountAndUnmodifiableResultHold() {
        assertTrue(DocumentSelection.isImageOnly(new String[]{"image/png", ".webp"}));
        assertFalse(DocumentSelection.isImageOnly(new String[]{"image/png", "application/zip"}));
        assertFalse(DocumentSelection.isImageOnly(null));
        assertEquals(1, DocumentSelection.maxCount(false));
        assertEquals(DocumentSelection.LIMIT, DocumentSelection.maxCount(true));

        List<String> selected = DocumentSelection.collect(true, 2, i -> "doc-" + i, ignored -> true);
        assertEquals(Arrays.asList("doc-0", "doc-1"), selected);
        assertThrows(UnsupportedOperationException.class, () -> selected.add("doc-2"));
    }

    @Test public void collectReturnsUnmodifiableListAndIsImageOnlyMatchesMimeType() {
        List<String> selected = DocumentSelection.collect(true, 2, i -> "uri-" + i, value -> true);
        assertThrows(UnsupportedOperationException.class, () -> selected.add("uri-extra"));
        assertTrue(DocumentSelection.isImageOnly(new String[]{"image/png", ".webp"}));
        assertFalse(DocumentSelection.isImageOnly(new String[]{"image/png", "application/json"}));
        assertFalse(DocumentSelection.isImageOnly(null));
    }

    @Test public void imagePredicateMaxCountAndUnmodifiableResultHold() {
        assertTrue(DocumentSelection.isImageOnly(new String[]{"image/png", ".webp"}));
        assertFalse(DocumentSelection.isImageOnly(new String[]{"image/png", "application/zip"}));
        assertFalse(DocumentSelection.isImageOnly(null));
        assertEquals(1, DocumentSelection.maxCount(false));
        assertEquals(DocumentSelection.LIMIT, DocumentSelection.maxCount(true));

        List<String> selected = DocumentSelection.collect(true, 2, i -> "doc-" + i, ignored -> true);
        assertEquals(Arrays.asList("doc-0", "doc-1"), selected);
        assertThrows(UnsupportedOperationException.class, () -> selected.add("doc-2"));
    }
}
