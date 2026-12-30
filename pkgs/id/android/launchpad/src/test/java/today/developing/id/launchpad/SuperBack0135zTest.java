package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.*;

public class SuperBack0135zTest {

    @Test
    public void constantsAndHandledPredicateMatchContract() {
        assertEquals(400L, SuperBack.TIMEOUT_MS);
        assertTrue(SuperBack.CHECK_SCRIPT.contains("window.idSuperHandleBack"));

        assertTrue(SuperBack.handled("true"));
        assertFalse(SuperBack.handled("false"));
        assertFalse(SuperBack.handled("TRUE"));
        assertFalse(SuperBack.handled(" true "));
        assertFalse(SuperBack.handled("null"));
        assertFalse(SuperBack.handled(""));
        assertFalse(SuperBack.handled(null));
    }

    @Test
    public void isSuperPageAcceptsCanonicalHostedPathsOnly() {
        assertTrue(SuperBack.isSuperPage(CatalogRouting.ORIGIN + "/try/super"));
        assertTrue(SuperBack.isSuperPage(CatalogRouting.ORIGIN + "/try/super/"));
        assertTrue(SuperBack.isSuperPage(CatalogRouting.ORIGIN + "/try/super/notes?tab=1#top"));

        assertFalse(SuperBack.isSuperPage(null));
        assertFalse(SuperBack.isSuperPage(""));
        assertFalse(SuperBack.isSuperPage(CatalogRouting.ORIGIN + "/try/super-other"));
        assertFalse(SuperBack.isSuperPage(CatalogRouting.ORIGIN + "/try/player/?app=super"));
        assertFalse(SuperBack.isSuperPage("http://id-launchpad.developing-today.workers.dev/try/super/"));
        assertFalse(SuperBack.isSuperPage("https://example.com/try/super/"));
    }

    @Test
    public void generationTokensAreMonotonicSingleFireAndCancelSafe() {
        SuperBack coordinator = new SuperBack();
        assertFalse(coordinator.hasPending());
        assertFalse(coordinator.complete(0));
        assertFalse(coordinator.complete(1));

        long g1 = coordinator.nextGeneration();
        assertEquals(1L, g1);
        assertTrue(coordinator.hasPending());
        assertTrue(coordinator.complete(g1));
        assertFalse(coordinator.hasPending());
        assertFalse(coordinator.complete(g1));

        long g2 = coordinator.nextGeneration();
        long g3 = coordinator.nextGeneration();
        assertEquals(2L, g2);
        assertEquals(3L, g3);
        assertTrue(coordinator.hasPending());
        assertFalse(coordinator.complete(g2));
        assertTrue(coordinator.hasPending());

        coordinator.cancel();
        assertFalse(coordinator.hasPending());
        assertFalse(coordinator.complete(g3));

        long g4 = coordinator.nextGeneration();
        assertEquals(4L, g4);
        assertTrue(coordinator.complete(g4));
    }
}
