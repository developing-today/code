package today.developing.id.launchpad;

import org.junit.Test;

import java.util.Arrays;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

import static org.junit.Assert.*;

public class PlayerHistory2344zTest {
    @Test
    public void restoresOnlyInstalledAppsAndFallsBackToInitial() {
        Set<String> installed = new HashSet<>(Arrays.asList("alpha", "beta", "gamma"));
        PlayerHistory restored = new PlayerHistory(installed, "gamma", Arrays.asList("unknown", "alpha", "beta"));
        assertEquals("beta", restored.current());
        assertEquals("alpha", restored.root());
        assertEquals("alpha", restored.peekPrevious());
        assertTrue(restored.canGoBack());
        assertEquals(2, restored.size());
        assertEquals(1, restored.backDepth());
        assertEquals(2, restored.distinctCount());

        PlayerHistory fallback = new PlayerHistory(installed, "gamma", Collections.singletonList("missing"));
        assertEquals("gamma", fallback.current());
        assertEquals(1, fallback.size());
        assertFalse(fallback.canGoBack());
        assertNull(fallback.peekPrevious());
    }

    @Test
    public void deduplicatesConsecutiveVisitsAndEnforcesMaxEntries() {
        Set<String> installed = new HashSet<>();
        for (int i = 0; i < 40; i++) {
            installed.add("app-" + i);
        }
        PlayerHistory history = new PlayerHistory(installed, "app-0", null);
        assertTrue(history.visitAppId("app-0"));
        assertEquals(1, history.size());

        for (int i = 1; i < 36; i++) {
            assertTrue(history.visitAppId("app-" + i));
        }
        assertEquals(PlayerHistory.MAX_ENTRIES, history.size());
        assertEquals(PlayerHistory.MAX_ENTRIES, history.capacity());
        assertTrue(history.isAtCapacity());
        assertTrue(history.isAtLimit());
        assertEquals(0, history.remainingCapacity());
        assertEquals("app-4", history.root());
        assertEquals("app-35", history.current());
    }

    @Test
    public void removeAppCollapsesNewlyAdjacentDuplicatesAndBackNavigationWorks() {
        Set<String> installed = new HashSet<>(Arrays.asList("a", "b", "c"));
        PlayerHistory history = new PlayerHistory(installed, "a", Arrays.asList("a", "b", "a", "c", "a"));
        assertEquals(Arrays.asList("a", "b", "a", "c", "a"), history.snapshot());

        assertTrue(history.removeApp("b"));
        assertEquals(Arrays.asList("a", "c", "a"), history.snapshot());
        assertFalse(history.contains("b"));
        assertFalse(history.removeApp("b"));
        assertFalse(history.removeApp(null));

        assertEquals("c", history.backTo("c"));
        assertEquals(Arrays.asList("a", "c"), history.snapshot());
        assertNull(history.backTo("missing"));
        assertEquals(Arrays.asList("a", "c"), history.snapshot());

        assertEquals("/try/player/?app=c", history.currentBrowserPath());
        assertEquals("/try/player/?app=c", history.browserPath(OfflineAssets.page("c")));
        assertNull(history.browserPath(OfflineAssets.page("a")));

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
    public void popToAppUnwindsToMostRecentOccurrence() {
        Set<String> installed = new HashSet<>(Arrays.asList("a", "b", "c"));
        PlayerHistory history = new PlayerHistory(installed, "a", Arrays.asList("a", "b", "c", "b", "a"));
        assertTrue(history.popToApp("b"));
        assertEquals(Arrays.asList("a", "b", "c", "b"), history.snapshot());
        assertEquals("c", history.previous());
        assertFalse(history.popToApp("missing"));
        assertFalse(history.popToApp(null));
        assertTrue(history.isInstalled("a"));
        assertFalse(history.isInstalled("missing"));
        assertEquals(3, history.installedApps().size());
    }
}
