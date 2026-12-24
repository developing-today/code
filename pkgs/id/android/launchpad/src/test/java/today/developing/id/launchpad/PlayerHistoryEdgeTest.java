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

public class PlayerHistoryEdgeTest {
    private static Set<String> setOf(String... items) {
        return new HashSet<String>(Arrays.asList(items));
    }

    @Test
    public void rootReturnsNullWhenEmptyAndFirstVisitedOtherwise() {
        PlayerHistory empty = new PlayerHistory(setOf("a"), null, null);
        assertNull(empty.root());

        PlayerHistory history = new PlayerHistory(setOf("a", "b"), "a", null);
        history.visit(OfflineAssets.page("b"));
        assertEquals("a", history.root());
        assertEquals("b", history.current());
    }

    @Test
    public void removeAppCompactsAdjacentDuplicatesAndHandlesMissingIds() {
        PlayerHistory history = new PlayerHistory(
                setOf("a", "b", "c"),
                null,
                Arrays.asList("a", "b", "a", "c")
        );
        assertFalse(history.removeApp(null));
        assertFalse(history.removeApp("missing"));

        assertTrue(history.removeApp("b"));
        assertEquals(Arrays.asList("a", "c"), history.snapshot());
        assertEquals("a", history.root());
        assertEquals("c", history.current());

        assertTrue(history.removeApp("c"));
        assertEquals(Collections.singletonList("a"), history.snapshot());
        assertFalse(history.canGoBack());
    }
}
