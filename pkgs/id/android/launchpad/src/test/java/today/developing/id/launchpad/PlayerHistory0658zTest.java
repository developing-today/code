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
import static org.junit.Assert.fail;

public final class PlayerHistory0658zTest {

    @Test
    public void constructorFiltersUninstalledDedupesAndProtectsInstalledSet() {
        PlayerHistory empty = new PlayerHistory(null, "a", Collections.singletonList("a"));
        assertTrue(empty.isEmpty());
        assertEquals(0, empty.size());
        assertEquals(PlayerHistory.MAX_ENTRIES, empty.capacity());
        assertEquals(PlayerHistory.MAX_ENTRIES, empty.remainingCapacity());
        assertNull(empty.current());
        assertNull(empty.root());
        assertNull(empty.currentBrowserPath());
        assertTrue(empty.installedApps().isEmpty());

        Set<String> installed = new HashSet<>(Arrays.asList("a", "b", "c"));
        PlayerHistory restored = new PlayerHistory(
                installed, "c", Arrays.asList("ghost", "a", "a", null, "b"));
        installed.add("d");
        assertFalse(restored.isInstalled("d"));
        assertEquals(Arrays.asList("a", "b"), restored.snapshot());
        assertEquals("a", restored.root());
        assertEquals("b", restored.current());
        assertEquals("/try/player/?app=b", restored.currentBrowserPath());

        try {
            restored.installedApps().add("z");
            fail("Expected UnsupportedOperationException for unmodifiable installedApps");
        } catch (UnsupportedOperationException expected) {
            // expected
        }

        PlayerHistory fallback = new PlayerHistory(
                new HashSet<>(Arrays.asList("a", "b")), "b", Collections.singletonList("ghost"));
        assertEquals(Collections.singletonList("b"), fallback.snapshot());
    }

    @Test
    public void visitNavigationAndBrowserPathGuardAgainstRacingClicks() {
        Set<String> installed = new HashSet<>(Arrays.asList("a", "b", "c"));
        PlayerHistory history = new PlayerHistory(installed, "a", null);

        assertTrue(history.visitAppId("a"));
        assertEquals(1, history.size());
        assertFalse(history.canGoBack());
        assertNull(history.peekPrevious());
        assertNull(history.previous());

        assertFalse(history.visitAppId("uninstalled"));
        assertFalse(history.visitAppId(null));
        assertTrue(history.visitAppId("b"));
        assertTrue(history.visit(OfflineAssets.page("c")));

        assertTrue(history.canGoBack());
        assertEquals(2, history.backDepth());
        assertEquals(3, history.distinctCount());
        assertEquals("b", history.peekPrevious());
        assertEquals("/try/player/?app=c", history.browserPath(OfflineAssets.page("c")));
        assertNull(history.browserPath(OfflineAssets.page("a")));
        assertNull(history.browserPath(OfflineAssets.page("uninstalled")));

        assertEquals("b", history.previous());
        assertEquals("b", history.current());
        assertTrue(history.contains("a"));
        assertFalse(history.contains("c"));
    }

    @Test
    public void capacityEvictsOldestEntriesAtMaxEntries() {
        Set<String> installed = new HashSet<>(Arrays.asList("a", "b"));
        PlayerHistory history = new PlayerHistory(installed, null, null);

        for (int i = 0; i < PlayerHistory.MAX_ENTRIES + 5; i++) {
            assertTrue(history.visitAppId((i % 2 == 0) ? "a" : "b"));
        }
        assertEquals(PlayerHistory.MAX_ENTRIES, history.size());
        assertTrue(history.isAtCapacity());
        assertTrue(history.isAtLimit());
        assertEquals(0, history.remainingCapacity());
        assertEquals(2, history.distinctCount());
        assertEquals("b", history.root());
        assertEquals("a", history.current());
    }

    @Test
    public void removeAppCollapsesNewlyAdjacentDuplicates() {
        Set<String> installed = new HashSet<>(Arrays.asList("a", "b", "c"));
        PlayerHistory history = new PlayerHistory(
                installed, null, Arrays.asList("a", "b", "a", "c", "b"));

        assertFalse(history.removeApp(null));
        assertFalse(history.removeApp("ghost"));
        assertTrue(history.removeApp("b"));
        assertEquals(Arrays.asList("a", "c"), history.snapshot());
    }

    @Test
    public void unwindOperationsAndDefensiveSnapshotWorkCleanly() {
        Set<String> installed = new HashSet<>(Arrays.asList("a", "b", "c"));
        PlayerHistory history = new PlayerHistory(
                installed, null, Arrays.asList("a", "b", "c", "b", "a"));

        ArrayList<String> snap = history.snapshot();
        snap.clear();
        assertEquals(5, history.size());

        assertFalse(history.popToApp(null));
        assertFalse(history.popToApp("ghost"));
        assertTrue(history.popToApp("b"));
        assertEquals(Arrays.asList("a", "b", "c", "b"), history.snapshot());

        assertNull(history.backTo(null));
        assertNull(history.backTo("ghost"));
        assertEquals("c", history.backTo("c"));
        assertEquals(Arrays.asList("a", "b", "c"), history.snapshot());

        assertEquals("a", history.popToRoot());
        assertEquals(Collections.singletonList("a"), history.snapshot());

        history.clear();
        assertTrue(history.isEmpty());
        assertNull(history.popToRoot());
    }
}
