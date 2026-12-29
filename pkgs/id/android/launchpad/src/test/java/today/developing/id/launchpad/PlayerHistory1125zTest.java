package today.developing.id.launchpad;

import org.junit.Test;

import java.util.Arrays;
import java.util.Collections;
import java.util.HashSet;
import java.util.Set;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/**
 * Pure-JVM regression tests for {@link PlayerHistory} stack navigation,
 * app removal compaction, race-safe browserPath resolution, and capacity limits.
 */
public final class PlayerHistory1125zTest {

    @Test
    public void restoresOnlyInstalledAppsAndDeduplicatesConsecutiveVisits() {
        Set<String> installed = new HashSet<>(Arrays.asList("alpha", "beta", "gamma"));
        PlayerHistory history = new PlayerHistory(
                installed,
                "alpha",
                Arrays.asList("uninstalled", "alpha", "alpha", "beta"));

        assertEquals(2, history.size());
        assertEquals("alpha", history.root());
        assertEquals("beta", history.current());
        assertEquals("alpha", history.peekPrevious());
        assertTrue(history.canGoBack());
        assertEquals(1, history.backDepth());
        assertEquals("/try/player/?app=beta", history.currentBrowserPath());

        // browserPath rejects a stale page racing behind current().
        assertNull(history.browserPath(OfflineAssets.page("alpha")));
        assertEquals("/try/player/?app=beta", history.browserPath(OfflineAssets.page("beta")));

        // Uninstalled app visits are ignored.
        assertFalse(history.visitAppId("delta"));
        assertEquals(2, history.size());
    }

    @Test
    public void removeAppCompactsNewlyAdjacentDuplicatesAndUnwindMethodsWork() {
        Set<String> installed = new HashSet<>(Arrays.asList("alpha", "beta", "gamma"));
        PlayerHistory history = new PlayerHistory(
                installed,
                null,
                Arrays.asList("alpha", "beta", "alpha", "gamma"));

        assertEquals(4, history.size());
        assertEquals(3, history.distinctCount());

        // Removing beta brings alpha and alpha together; compaction collapses them.
        assertTrue(history.removeApp("beta"));
        assertFalse(history.removeApp("beta"));
        assertEquals(Arrays.asList("alpha", "gamma"), history.snapshot());

        assertTrue(history.visitAppId("beta"));
        assertEquals("beta", history.current());
        assertEquals("gamma", history.backTo("gamma"));
        assertEquals(Arrays.asList("alpha", "gamma"), history.snapshot());

        assertTrue(history.visitAppId("beta"));
        assertEquals("alpha", history.popToRoot());
        assertEquals(1, history.size());
        assertFalse(history.canGoBack());

        assertNull(history.previous());
        history.clear();
        assertTrue(history.isEmpty());
        assertNull(history.currentBrowserPath());
    }

    @Test
    public void capacityEvictsOldestEntriesAtMaxEntries() {
        Set<String> installed = new HashSet<>(Arrays.asList("app-a", "app-b"));
        PlayerHistory history = new PlayerHistory(installed, "app-a", Collections.<String>emptyList());

        for (int i = 0; i < PlayerHistory.MAX_ENTRIES + 5; i++) {
            String next = (i % 2 == 0) ? "app-b" : "app-a";
            assertTrue(history.visitAppId(next));
        }

        assertEquals(PlayerHistory.MAX_ENTRIES, history.size());
        assertEquals(PlayerHistory.MAX_ENTRIES, history.capacity());
        assertTrue(history.isAtCapacity());
        assertTrue(history.isAtLimit());
        assertEquals(0, history.remainingCapacity());
    }
}
