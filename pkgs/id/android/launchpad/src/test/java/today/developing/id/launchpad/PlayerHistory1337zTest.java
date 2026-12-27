package today.developing.id.launchpad;

import org.junit.Test;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashSet;
import java.util.Set;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/** Pure-JVM JUnit 4 unit tests for {@link PlayerHistory} stack navigation, capacity eviction, and compaction (Refs #5199). */
public final class PlayerHistory1337zTest {

    private static Set<String> installed(String... ids) {
        return new HashSet<>(Arrays.asList(ids));
    }

    @Test
    public void constructorFiltersRestoredEntriesToInstalledAppsAndFallsBackToInitial() {
        PlayerHistory history = new PlayerHistory(
                installed("alpha", "beta"),
                "alpha",
                Arrays.asList("unknown", null, "beta", "beta", "alpha"));

        assertEquals(2, history.size());
        assertEquals("beta", history.root());
        assertEquals("alpha", history.current());
        assertEquals("beta", history.peekPrevious());
        assertTrue(history.canGoBack());
        assertEquals(1, history.backDepth());
        assertEquals(2, history.distinctCount());
        assertTrue(history.isInstalled("alpha"));
        assertFalse(history.isInstalled("unknown"));
        assertEquals("/try/player/?app=alpha", history.currentBrowserPath());
        assertEquals("/try/player/?app=alpha", history.browserPath(OfflineAssets.page("alpha")));
        assertNull(history.browserPath(OfflineAssets.page("beta")));

        // Restored list containing only unknown apps falls back to initial.
        PlayerHistory fallback = new PlayerHistory(
                installed("alpha"),
                "alpha",
                Collections.singletonList("missing"));
        assertEquals(1, fallback.size());
        assertEquals("alpha", fallback.current());
        assertFalse(fallback.canGoBack());
        assertNull(fallback.peekPrevious());
    }

    @Test
    public void removeAppCompactsNewlyAdjacentDuplicatesAndPreservesStackOrder() {
        PlayerHistory history = new PlayerHistory(
                installed("a", "b", "c"),
                null,
                Arrays.asList("a", "b", "a", "c", "b", "c"));

        assertEquals(Arrays.asList("a", "b", "a", "c", "b", "c"), history.snapshot());
        assertTrue(history.removeApp("b"));
        // Removing "b" makes ("a", "a") and ("c", "c") adjacent, collapsing to ["a", "c"].
        assertEquals(Arrays.asList("a", "c"), history.snapshot());
        assertEquals("c", history.current());
        assertEquals("a", history.root());
        assertFalse(history.contains("b"));
        assertFalse(history.removeApp("b"));
        assertFalse(history.removeApp(null));
    }

    @Test
    public void popToAppBackToPopToRootAndClearMaintainConsistentState() {
        PlayerHistory history = new PlayerHistory(
                installed("a", "b", "c", "d"),
                "a",
                null);
        assertTrue(history.visitAppId("b"));
        assertTrue(history.visitAppId("c"));
        assertTrue(history.visitAppId("b"));
        assertTrue(history.visitAppId("d"));
        assertFalse(history.visitAppId("not-installed"));

        // backTo unwinds to the most recent occurrence of "b".
        assertEquals("b", history.backTo("b"));
        assertEquals(Arrays.asList("a", "b", "c", "b"), history.snapshot());
        assertNull(history.backTo("missing"));

        assertTrue(history.popToApp("c"));
        assertEquals("c", history.current());
        assertFalse(history.popToApp("d"));

        assertEquals("b", history.previous());
        assertEquals("a", history.popToRoot());
        assertEquals(1, history.size());
        assertNull(history.previous());

        history.clear();
        assertTrue(history.isEmpty());
        assertNull(history.current());
        assertNull(history.root());
        assertNull(history.currentBrowserPath());
    }

    @Test
    public void capacityEvictsOldestEntriesAtMaxEntriesLimit() {
        Set<String> apps = new HashSet<>();
        for (int i = 0; i < 40; i++) {
            apps.add("app-" + i);
        }
        PlayerHistory history = new PlayerHistory(apps, null, null);
        assertEquals(PlayerHistory.MAX_ENTRIES, history.capacity());
        assertEquals(PlayerHistory.MAX_ENTRIES, history.remainingCapacity());
        assertFalse(history.isAtCapacity());
        assertFalse(history.isAtLimit());

        for (int i = 0; i < 40; i++) {
            assertTrue(history.visitAppId("app-" + i));
        }

        assertEquals(PlayerHistory.MAX_ENTRIES, history.size());
        assertEquals(0, history.remainingCapacity());
        assertTrue(history.isAtCapacity());
        assertTrue(history.isAtLimit());
        assertEquals("app-8", history.root());
        assertEquals("app-39", history.current());

        // Snapshot returns a defensive copy.
        ArrayList<String> snap = history.snapshot();
        snap.clear();
        assertEquals(PlayerHistory.MAX_ENTRIES, history.size());
    }
}
