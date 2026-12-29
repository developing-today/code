package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

/** Pure-JVM JUnit 4 tests for {@link SuperBack} Super-page matching and generation tokens. */
public final class SuperBack1849zTest {

    @Test
    public void isSuperPageMatchesOnlySameOriginHttpsSuperPaths() {
        assertTrue(SuperBack.isSuperPage(CatalogRouting.ORIGIN + "/try/super"));
        assertTrue(SuperBack.isSuperPage(CatalogRouting.ORIGIN + "/try/super/"));
        assertTrue(SuperBack.isSuperPage(CatalogRouting.ORIGIN + "/try/super/settings?tab=1"));

        assertFalse(SuperBack.isSuperPage(CatalogRouting.ORIGIN + "/try/super-other/"));
        assertFalse(SuperBack.isSuperPage(CatalogRouting.STORE));
        assertFalse(SuperBack.isSuperPage("https://evil.example/try/super/"));
        assertFalse(SuperBack.isSuperPage("http://id-launchpad.developing-today.workers.dev/try/super/"));
        assertFalse(SuperBack.isSuperPage(""));
        assertFalse(SuperBack.isSuperPage(null));
    }

    @Test
    public void handledMatchesExactJsBooleanTrueString() {
        assertTrue(SuperBack.handled("true"));
        assertFalse(SuperBack.handled("false"));
        assertFalse(SuperBack.handled("TRUE"));
        assertFalse(SuperBack.handled("null"));
        assertFalse(SuperBack.handled(""));
        assertFalse(SuperBack.handled(null));
        assertEquals(400L, SuperBack.TIMEOUT_MS);
        assertTrue(SuperBack.CHECK_SCRIPT.contains("idSuperHandleBack"));
    }

    @Test
    public void generationTokensAreSingleFireAndSupersedeOlderRequests() {
        SuperBack coordinator = new SuperBack();
        assertFalse(coordinator.hasPending());
        assertFalse(coordinator.complete(0L));
        assertFalse(coordinator.complete(1L));

        long g1 = coordinator.nextGeneration();
        assertTrue(g1 > 0L);
        assertTrue(coordinator.hasPending());

        // Advancing generation supersedes g1; only g2 may complete once.
        long g2 = coordinator.nextGeneration();
        assertTrue(g2 > g1);
        assertFalse(coordinator.complete(g1));
        assertTrue(coordinator.hasPending());
        assertTrue(coordinator.complete(g2));
        assertFalse(coordinator.hasPending());
        assertFalse(coordinator.complete(g2));

        // Cancel invalidates any pending token.
        long g3 = coordinator.nextGeneration();
        assertTrue(coordinator.hasPending());
        coordinator.cancel();
        assertFalse(coordinator.hasPending());
        assertFalse(coordinator.complete(g3));
    }
}
