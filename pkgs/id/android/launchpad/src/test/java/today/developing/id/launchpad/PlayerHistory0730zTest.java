package today.developing.id.launchpad;

import org.junit.Test;

import java.util.Arrays;
import java.util.HashSet;
import java.util.Set;

import static org.junit.Assert.*;

/** Unit tests for PlayerHistory bounded stack capacity, compaction, and unwind operations. */
public final class PlayerHistory0730zTest {
    private static Set<String> installedSet(String... ids) {
        return new HashSet<String>(Arrays.asList(ids));
    }

    @Test public void visitDeduplicatesConsecutiveEntriesAndEvictsOldestAtMaxCapacity() {
        Set<String> installed = new HashSet<String>();
        for (int i = 0; i < 40; i++) {
            installed.add("app-" + i);
        }

        PlayerHistory history = new PlayerHistory(installed, "app-0", null);
        assertEquals(1, history.size());
        assertEquals(PlayerHistory.MAX_ENTRIES, history.capacity());
        assertEquals("app-0", history.current());
        assertEquals("/try/player/?app=app-0", history.currentBrowserPath());

        // Visiting the current app again is a no-op.
        assertTrue(history.visitAppId("app-0"));
        assertEquals(1, history.size());

        // Uninstalled app IDs are rejected without mutating the stack.
        assertFalse(history.visitAppId("not-installed"));
        assertEquals(1, history.size());

        for (int i = 1; i < 40; i++) {
            assertTrue(history.visitAppId("app-" + i));
        }

        assertTrue(history.isAtCapacity());
        assertTrue(history.isAtLimit());
        assertEquals(PlayerHistory.MAX_ENTRIES, history.size());
        assertEquals(0, history.remainingCapacity());
        assertEquals("app-8", history.root());
        assertEquals("app-39", history.current());
        assertEquals("app-38", history.peekPrevious());
        assertEquals(PlayerHistory.MAX_ENTRIES - 1, history.backDepth());
    }

    @Test public void removeAppCompactsNewlyAdjacentDuplicates() {
        Set<String> installed = installedSet("alpha", "beta", "gamma");
        PlayerHistory history = new PlayerHistory(
                installed,
                null,
                Arrays.asList("alpha", "beta", "alpha", "gamma", "beta"));

        assertEquals(Arrays.asList("alpha", "beta", "alpha", "gamma", "beta"), history.snapshot());
        assertTrue(history.removeApp("beta"));
        assertEquals(Arrays.asList("alpha", "gamma"), history.snapshot());
        assertFalse(history.contains("beta"));
        assertEquals(2, history.distinctCount());

        assertFalse(history.removeApp("beta"));
        assertFalse(history.removeApp(null));
    }

    @Test public void backToPopToAppAndPopToRootUnwindCleanly() {
        Set<String> installed = installedSet("a", "b", "c", "d");
        PlayerHistory history = new PlayerHistory(installed, null, Arrays.asList("a", "b", "c", "b", "d"));

        assertEquals("b", history.backTo("b"));
        assertEquals(Arrays.asList("a", "b", "c", "b"), history.snapshot());
        assertNull(history.backTo("missing"));
        assertEquals(4, history.size());

        assertTrue(history.popToApp("c"));
        assertEquals("c", history.current());
        assertFalse(history.popToApp("d"));

        assertEquals("a", history.popToRoot());
        assertEquals(1, history.size());
        assertFalse(history.canGoBack());
        assertNull(history.previous());

        history.clear();
        assertTrue(history.isEmpty());
        assertNull(history.currentBrowserPath());
    }
}
