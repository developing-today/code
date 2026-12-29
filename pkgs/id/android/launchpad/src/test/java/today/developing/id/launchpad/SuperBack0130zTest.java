package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.*;

public final class SuperBack0130zTest {
    @Test
    public void generationTokensAreMonotonicSingleFireAndCancelable() {
        SuperBack coordinator = new SuperBack();
        assertFalse(coordinator.hasPending());
        assertFalse(coordinator.complete(0));
        assertFalse(coordinator.complete(1));

        long g1 = coordinator.nextGeneration();
        assertEquals(1L, g1);
        assertTrue(coordinator.hasPending());

        long g2 = coordinator.nextGeneration();
        assertEquals(2L, g2);
        assertFalse(coordinator.complete(g1));
        assertTrue(coordinator.hasPending());

        assertTrue(coordinator.complete(g2));
        assertFalse(coordinator.hasPending());
        assertFalse(coordinator.complete(g2));

        long g3 = coordinator.nextGeneration();
        assertEquals(3L, g3);
        coordinator.cancel();
        assertFalse(coordinator.hasPending());
        assertFalse(coordinator.complete(g3));
    }

    @Test
    public void isSuperPageAndHandledEnforceStrictContracts() {
        assertTrue(SuperBack.isSuperPage(CatalogRouting.SUPER_URL));
        assertTrue(SuperBack.isSuperPage(CatalogRouting.ORIGIN + "/try/super/arcade"));
        assertFalse(SuperBack.isSuperPage(CatalogRouting.ORIGIN + "/try/super-other/"));
        assertFalse(SuperBack.isSuperPage("http://id-launchpad.developing-today.workers.dev/try/super/"));
        assertFalse(SuperBack.isSuperPage("https://evil.example/try/super/"));

        assertTrue(SuperBack.handled("true"));
        assertFalse(SuperBack.handled("True"));
        assertFalse(SuperBack.handled("false"));
        assertFalse(SuperBack.handled("null"));
        assertFalse(SuperBack.handled(null));
        assertTrue(SuperBack.CHECK_SCRIPT.contains("idSuperHandleBack"));
        assertTrue(SuperBack.TIMEOUT_MS > 0L);
    }
}
