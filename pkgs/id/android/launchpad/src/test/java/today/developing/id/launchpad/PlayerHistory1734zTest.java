package today.developing.id.launchpad;

import java.util.Arrays;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/** Pure-JVM JUnit 4 tests for {@link PlayerHistory} stack navigation, capacity, and compaction. */
public final class PlayerHistory1734zTest {

    private static Set<String> installed(String... ids) {
        return new HashSet<>(Arrays.asList(ids));
    }

    @Test
    public void initialAndVisitTrackCurrentRootAndConsecutiveDeduplication() {
        PlayerHistory history = new PlayerHistory(installed("alpha", "beta", "gamma"), "alpha", null);

        assertFalse(history.isEmpty());
        assertEquals(1, history.size());
        assertEquals("alpha", history.current());
        assertEquals("alpha", history.root());
        assertNull(history.peekPrevious());
        assertFalse(history.canGoBack());
        assertEquals(0, history.backDepth());
        assertEquals("/try/player/?app=alpha", history.currentBrowserPath());
        assertEquals("/try/player/?app=alpha", history.browserPath(OfflineAssets.page("alpha")));
        assertNull(history.browserPath(OfflineAssets.page("beta")));

        assertTrue(history.visitAppId("alpha"));
        assertEquals(1, history.size());

        assertTrue(history.visitAppId("beta"));
        assertEquals(2, history.size());
        assertEquals("beta", history.current());
        assertEquals("alpha", history.peekPrevious());
        assertTrue(history.canGoBack());
        assertEquals(1, history.backDepth());

        assertFalse(history.visitAppId("uninstalled"));
        assertFalse(history.visitAppId(null));
        assertEquals("beta", history.current());
    }

    @Test
    public void previousPopToRootPopToAppAndBackToUnwindStack() {
        PlayerHistory history = new PlayerHistory(
                installed("alpha", "beta", "gamma"),
                "alpha",
                Arrays.asList("alpha", "beta", "gamma", "beta"));

        assertEquals(4, history.size());
        assertEquals(3, history.distinctCount());
        assertEquals("beta", history.current());

        assertEquals("gamma", history.previous());
        assertEquals(3, history.size());

        assertEquals("beta", history.backTo("beta"));
        assertEquals(2, history.size());
        assertNull(history.backTo("missing"));

        assertTrue(history.visitAppId("gamma"));
        assertTrue(history.popToApp("alpha"));
        assertEquals(1, history.size());
        assertEquals("alpha", history.current());

        assertTrue(history.visitAppId("beta"));
        assertTrue(history.visitAppId("gamma"));
        assertEquals("alpha", history.popToRoot());
        assertEquals(1, history.size());
        assertNull(history.previous());
    }

    @Test
    public void removeAppCollapsesNewlyAdjacentDuplicates() {
        PlayerHistory history = new PlayerHistory(
                installed("alpha", "beta", "gamma"),
                null,
                Arrays.asList("alpha", "beta", "alpha", "gamma"));

        assertEquals(4, history.size());
        assertTrue(history.removeApp("beta"));
        assertEquals(Arrays.asList("alpha", "gamma"), history.snapshot());
        assertFalse(history.contains("beta"));
        assertFalse(history.removeApp("beta"));
        assertFalse(history.removeApp(null));
    }

    @Test
    public void capacityEvictsOldestEntryWhenExceedingMaxEntries() {
        Set<String> apps = installed("app-a", "app-b");
        PlayerHistory history = new PlayerHistory(apps, "app-a", Collections.<String>emptyList());

        for (int i = 0; i < PlayerHistory.MAX_ENTRIES + 5; i++) {
            assertTrue(history.visitAppId((i % 2 == 0) ? "app-b" : "app-a"));
        }

        assertEquals(PlayerHistory.MAX_ENTRIES, history.capacity());
        assertEquals(PlayerHistory.MAX_ENTRIES, history.size());
        assertEquals(0, history.remainingCapacity());
        assertTrue(history.isAtCapacity());
        assertTrue(history.isAtLimit());

        history.clear();
        assertTrue(history.isEmpty());
        assertEquals(0, history.size());
        assertNull(history.current());
        assertNull(history.root());
        assertNull(history.currentBrowserPath());
    }

    @Test
    public void restoredListIgnoresUninstalledAppsAndFallsBackToInitial() {
        List<String> restored = Arrays.asList("unknown-1", "unknown-2");
        PlayerHistory history = new PlayerHistory(installed("alpha"), "alpha", restored);

        assertEquals(1, history.size());
        assertEquals("alpha", history.current());
        assertTrue(history.isInstalled("alpha"));
        assertFalse(history.isInstalled("unknown-1"));
        assertEquals(1, history.installedApps().size());
    }
}
