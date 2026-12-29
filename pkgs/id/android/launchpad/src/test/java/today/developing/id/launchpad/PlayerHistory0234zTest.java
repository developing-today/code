package today.developing.id.launchpad;

import org.junit.Test;

import java.util.Arrays;
import java.util.Collections;
import java.util.HashSet;
import java.util.Set;

import static org.junit.Assert.*;

/** Edge-case tests for {@link PlayerHistory} compaction and capacity invariants (Refs #25105). */
public final class PlayerHistory0234zTest {

    @Test public void removeAppCompactsNewlyAdjacentDuplicatesAndUpdatesDepth() {
        Set<String> installed = new HashSet<String>(Arrays.asList("a", "b", "c"));
        PlayerHistory history = new PlayerHistory(
                installed,
                "a",
                Arrays.asList("a", "b", "a", "c", "b")
        );

        assertFalse(history.isEmpty());
        assertTrue(history.canGoBack());
        assertEquals("a", history.root());
        assertEquals("b", history.current());
        assertEquals("c", history.peekPrevious());
        assertEquals(4, history.backDepth());
        assertEquals(3, history.distinctCount());
        assertEquals("/try/player/?app=b", history.currentBrowserPath());

        // Removing "b" leaves [a, a, c] -> compacted to [a, c].
        assertTrue(history.removeApp("b"));
        assertFalse(history.contains("b"));
        assertEquals(Arrays.asList("a", "c"), history.snapshot());
        assertEquals("c", history.current());
        assertEquals("a", history.peekPrevious());
        assertEquals(1, history.backDepth());
        assertFalse(history.removeApp("b"));
        assertFalse(history.removeApp(null));

        assertEquals("a", history.popToRoot());
        assertEquals(Collections.singletonList("a"), history.snapshot());
        assertFalse(history.canGoBack());
        assertEquals(0, history.backDepth());
    }

    @Test public void emptyInstalledSetAndCapacityCountersStayBounded() {
        PlayerHistory empty = new PlayerHistory(Collections.<String>emptySet(), "a", null);
        assertTrue(empty.isEmpty());
        assertNull(empty.current());
        assertNull(empty.root());
        assertNull(empty.peekPrevious());
        assertNull(empty.currentBrowserPath());
        assertNull(empty.popToRoot());
        assertFalse(empty.isInstalled("a"));
        assertFalse(empty.isInstalled(null));
        assertEquals(PlayerHistory.MAX_ENTRIES, empty.remainingCapacity());
        assertFalse(empty.isAtCapacity());

        Set<String> pair = new HashSet<String>(Arrays.asList("x", "y"));
        PlayerHistory full = new PlayerHistory(pair, "x", null);
        for (int i = 0; i < PlayerHistory.MAX_ENTRIES + 5; i++) {
            assertTrue(full.visit(OfflineAssets.page((i % 2 == 0) ? "y" : "x")));
        }
        assertTrue(full.isAtCapacity());
        assertEquals(0, full.remainingCapacity());
        assertEquals(PlayerHistory.MAX_ENTRIES - 1, full.backDepth());
        assertEquals(2, full.distinctCount());
    }
}
