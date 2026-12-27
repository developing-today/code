package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

/**
 * Pure-JVM JUnit 4 unit tests for {@link SuperBack} Android Back delegation,
 * same-origin Super route matching, and single-fire generation tokens (Refs #5199).
 */
public final class SuperBack1539zTest {

    @Test
    public void constantsAndJsResultHandlingMatchContract() {
        assertEquals(400L, SuperBack.TIMEOUT_MS);
        assertTrue(SuperBack.CHECK_SCRIPT.contains("window.idSuperHandleBack"));
        assertTrue(SuperBack.handled("true"));
        assertFalse(SuperBack.handled("false"));
        assertFalse(SuperBack.handled("TRUE"));
        assertFalse(SuperBack.handled("null"));
        assertFalse(SuperBack.handled(""));
        assertFalse(SuperBack.handled(null));
    }

    @Test
    public void isSuperPageMatchesOnlySameOriginSuperPaths() {
        assertTrue(SuperBack.isSuperPage(CatalogRouting.ORIGIN + "/try/super"));
        assertTrue(SuperBack.isSuperPage(CatalogRouting.ORIGIN + "/try/super/"));
        assertTrue(SuperBack.isSuperPage(CatalogRouting.ORIGIN + "/try/super/view?tab=apps#top"));

        assertFalse(SuperBack.isSuperPage(CatalogRouting.ORIGIN + "/try/super2/"));
        assertFalse(SuperBack.isSuperPage(CatalogRouting.ORIGIN + "/try/store/?id=super"));
        assertFalse(SuperBack.isSuperPage("http://id-launchpad.developing-today.workers.dev/try/super/"));
        assertFalse(SuperBack.isSuperPage("https://evil.example/try/super/"));
        assertFalse(SuperBack.isSuperPage(""));
        assertFalse(SuperBack.isSuperPage(null));
    }

    @Test
    public void generationTokenIsMonotonicSingleFireAndCancellable() {
        SuperBack coordinator = new SuperBack();
        assertFalse(coordinator.hasPending());
        assertFalse(coordinator.complete(0L));
        assertFalse(coordinator.complete(1L));

        long g1 = coordinator.nextGeneration();
        assertEquals(1L, g1);
        assertTrue(coordinator.hasPending());

        // Superseding with a newer back press invalidates g1.
        long g2 = coordinator.nextGeneration();
        assertEquals(2L, g2);
        assertTrue(coordinator.hasPending());
        assertFalse(coordinator.complete(g1));
        assertTrue(coordinator.hasPending());

        // Completing g2 fires once and clears pending state.
        assertTrue(coordinator.complete(g2));
        assertFalse(coordinator.hasPending());
        assertFalse(coordinator.complete(g2));

        // Cancelling clears an active generation and rejects late callbacks.
        long g3 = coordinator.nextGeneration();
        assertEquals(3L, g3);
        assertTrue(coordinator.hasPending());
        coordinator.cancel();
        assertFalse(coordinator.hasPending());
        assertFalse(coordinator.complete(g3));
    }
}
