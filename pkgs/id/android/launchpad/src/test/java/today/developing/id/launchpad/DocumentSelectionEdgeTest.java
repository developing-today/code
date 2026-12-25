package today.developing.id.launchpad;

import org.junit.Test;

import java.util.Arrays;
import java.util.Collections;
import java.util.List;

import static org.junit.Assert.*;

public class DocumentSelectionEdgeTest {
    @Test
    public void clampCountBoundsNegativeZeroAndOverflow() {
        assertEquals(0, DocumentSelection.clampCount(false, -5));
        assertEquals(0, DocumentSelection.clampCount(true, 0));
        assertEquals(1, DocumentSelection.clampCount(false, 42));
        assertEquals(DocumentSelection.LIMIT, DocumentSelection.clampCount(true, Integer.MAX_VALUE));
        assertEquals(12, DocumentSelection.clampCount(true, 12));
    }

    @Test
    public void normalizeAcceptTokensSplitsTrimsAndDeduplicates() {
        assertTrue(DocumentSelection.normalizeAcceptTokens(null).isEmpty());
        assertTrue(DocumentSelection.normalizeAcceptTokens(new String[0]).isEmpty());
        List<String> normalized = DocumentSelection.normalizeAcceptTokens(
                new String[]{" image/png , .jpg ", null, ",image/png, .webp "});
        assertEquals(Arrays.asList("image/png", ".jpg", ".webp"), normalized);
    }

    @Test
    public void collectReadablePrefixSkipsUnreadableAndRespectsSingleMode() {
        List<String> items = Arrays.asList("bad", "ok-1", null, "ok-2", "ok-1");
        List<String> multi = DocumentSelection.collectReadablePrefix(
                true, items.size(), items::get, s -> s.startsWith("ok-"));
        assertEquals(Arrays.asList("ok-1", "ok-2"), multi);

        List<String> single = DocumentSelection.collectReadablePrefix(
                false, items.size(), items::get, s -> s.startsWith("ok-"));
        assertTrue(single.isEmpty());

        List<String> singleOk = DocumentSelection.collectReadablePrefix(
                false, 3, i -> "doc-" + i, s -> true);
        assertEquals(Collections.singletonList("doc-0"), singleOk);
    }

    @Test
    public void strictCollectRejectsOutOfBoundsAndNullCallbacks() {
        assertTrue(DocumentSelection.collect(true, 0, i -> "a", s -> true).isEmpty());
        assertTrue(DocumentSelection.collect(true, DocumentSelection.LIMIT + 1, i -> "a", s -> true).isEmpty());
        assertTrue(DocumentSelection.collect(true, 1, null, s -> true).isEmpty());
        assertTrue(DocumentSelection.collect(true, 1, i -> "a", null).isEmpty());
    }
}
