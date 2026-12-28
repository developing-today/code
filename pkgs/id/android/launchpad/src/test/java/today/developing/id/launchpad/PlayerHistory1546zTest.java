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

public final class PlayerHistory1546zTest {
    @Test
    public void backDepthDistinctCountAndCapacityTrackStackState() {
        Set<String> installed = new HashSet<>(Arrays.asList("alpha", "beta", "gamma"));
        PlayerHistory empty = new PlayerHistory(installed, null, Collections.emptyList());
        assertEquals(0, empty.backDepth());
        assertEquals(PlayerHistory.MAX_ENTRIES, empty.remainingCapacity());
        assertFalse(empty.isAtCapacity());
        assertEquals(0, empty.distinctCount());
        assertNull(empty.currentBrowserPath());

        PlayerHistory history = new PlayerHistory(
                installed,
                null,
                Arrays.asList("alpha", "beta", "alpha", "gamma"));
        assertEquals(4, history.size());
        assertEquals(3, history.backDepth());
        assertEquals(PlayerHistory.MAX_ENTRIES - 4, history.remainingCapacity());
        assertEquals(3, history.distinctCount());
        assertEquals("/try/player/?app=gamma", history.currentBrowserPath());
    }

    @Test
    public void popToAppRewindsToMostRecentMatchWithoutMutatingOnMiss() {
        Set<String> installed = new HashSet<>(Arrays.asList("alpha", "beta", "gamma"));
        PlayerHistory history = new PlayerHistory(
                installed,
                null,
                Arrays.asList("alpha", "beta", "alpha", "gamma"));

        assertFalse(history.popToApp(null));
        assertFalse(history.popToApp("missing"));
        assertEquals(4, history.size());

        assertTrue(history.popToApp("alpha"));
        assertEquals("alpha", history.current());
        assertEquals(3, history.size());
        assertEquals(Arrays.asList("alpha", "beta", "alpha"), history.snapshot());
    }

    @Test
    public void popToRootCollapsesStackToInitialEntry() {
        Set<String> installed = new HashSet<>(Arrays.asList("alpha", "beta", "gamma"));
        PlayerHistory history = new PlayerHistory(
                installed,
                null,
                Arrays.asList("alpha", "beta", "gamma"));

        assertEquals("alpha", history.popToRoot());
        assertEquals(1, history.size());
        assertEquals(0, history.backDepth());
        assertFalse(history.canGoBack());

        history.clear();
        assertNull(history.popToRoot());
    }
}
