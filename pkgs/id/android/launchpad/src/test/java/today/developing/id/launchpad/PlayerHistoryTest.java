package today.developing.id.launchpad;

import org.junit.Test;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Random;
import java.util.Set;

import static org.junit.Assert.*;

public class PlayerHistoryTest {
    @Test public void navigationMatchesTheLast32DistinctConsecutiveApps() {
        // Oracle: reference list replay including Back, reload, recreation and repeated IDs.
        List<String> apps = Arrays.asList("chess", "notebook", "sketch", "vault");
        Set<String> installed = new java.util.HashSet<>(apps);
        PlayerHistory history = new PlayerHistory(installed, "chess", null);
        List<String> model = new ArrayList<>();
        model.add("chess");
        Random random = new Random(4711);
        for (int i = 0; i < 4000; ++i) {
            String id = apps.get(random.nextInt(apps.size()));
            switch (random.nextInt(6)) {
                case 0:
                    history = new PlayerHistory(installed, "chess", history.snapshot());
                    break;
                case 1:
                    if (model.size() < 2) assertNull(history.previous());
                    else {
                        model.remove(model.size() - 1);
                        assertEquals(model.get(model.size() - 1), history.previous());
                    }
                    break;
                default:
                    assertTrue(history.visit(OfflineAssets.page(id) + "&seed=" + i));
                    if (!model.get(model.size() - 1).equals(id)) model.add(id);
                    if (model.size() > 32) model.remove(0);
            }
            assertEquals(model, history.snapshot());
            assertEquals(model.get(model.size() - 1), history.current());
        }
    }

    @Test public void removedAppsAndForeignRoutesCannotBecomeHandoffs() {
        // Oracle: an exact installed app ID is the only allowed browser parameter.
        PlayerHistory history = new PlayerHistory(Set.of("notebook", "chess"), "chess",
                Arrays.asList(null, "chess", "gone", "notebook", "fake&room=x"));
        assertEquals(Arrays.asList("chess", "notebook"), history.snapshot());
        String current = OfflineAssets.page("notebook");
        assertEquals("/try/player/?app=notebook", history.browserPath(current + "&seed=17"));
        assertNull(history.browserPath(OfflineAssets.page("chess")));
        for (String bad : Arrays.asList(null, current + "#message", current + "&room=private",
                OfflineAssets.page("gone"), current.replace("appassets.androidplatform.net", "other.example"))) {
            assertFalse(history.visit(bad));
            assertNull(history.browserPath(bad));
        }
        assertEquals("notebook", history.current());
        assertNull(new PlayerHistory(Set.of(), "notebook", history.snapshot()).current());
    }

    @Test public void installedSetIsDefensivelyCopiedAndBackStateTracksDepth() {
        java.util.HashSet<String> mutable = new java.util.HashSet<>(Arrays.asList("chess", "notebook", null));
        PlayerHistory history = new PlayerHistory(mutable, "chess", null);
        mutable.clear();
        mutable.add("injected");

        assertEquals(1, history.size());
        assertFalse(history.canGoBack());
        assertFalse(history.visit(OfflineAssets.page("injected")));
        assertTrue(history.visit(OfflineAssets.page("notebook")));
        assertEquals(2, history.size());
        assertTrue(history.canGoBack());
        assertEquals("chess", history.previous());
        assertFalse(history.canGoBack());

        PlayerHistory empty = new PlayerHistory(null, "chess", Arrays.asList("chess"));
        assertEquals(0, empty.size());
        assertFalse(empty.canGoBack());
        assertNull(empty.current());
    }

    @Test public void peekPreviousMembershipAndClearWorkWithoutBreakingHistory() {
        PlayerHistory history = new PlayerHistory(
                new java.util.HashSet<>(Arrays.asList("chess", "notebook", "vault")), "chess", null);
        assertFalse(history.isEmpty());
        assertTrue(history.isInstalled("chess"));
        assertTrue(history.isInstalled("vault"));
        assertFalse(history.isInstalled("gone"));
        assertFalse(history.isInstalled(null));
        assertTrue(history.contains("chess"));
        assertFalse(history.contains("notebook"));
        assertFalse(history.contains(null));
        assertNull(history.peekPrevious());

        assertTrue(history.visit(OfflineAssets.page("notebook")));
        assertEquals("chess", history.peekPrevious());
        assertEquals("notebook", history.current());
        assertEquals(2, history.size());
        assertTrue(history.contains("notebook"));

        history.clear();
        assertTrue(history.isEmpty());
        assertEquals(0, history.size());
        assertNull(history.current());
        assertNull(history.peekPrevious());
        assertFalse(history.canGoBack());
        assertFalse(history.contains("chess"));
        assertTrue(history.visit(OfflineAssets.page("vault")));
        assertEquals("vault", history.current());
    }
}
