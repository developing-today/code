package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.*;

public final class SuperBack1730zTest {

    @Test
    public void constantsAndHandledPredicateMatchStrictContract() {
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
    public void isSuperPageMatchesExactAndNestedSameOriginPathsOnly() {
        assertTrue(SuperBack.isSuperPage(Catalog.ORIGIN + "/try/super"));
        assertTrue(SuperBack.isSuperPage(Catalog.ORIGIN + "/try/super/"));
        assertTrue(SuperBack.isSuperPage(Catalog.ORIGIN + "/try/super/index.html?tab=docs#top"));

        assertFalse(SuperBack.isSuperPage(Catalog.ORIGIN + "/try/superhero"));
        assertFalse(SuperBack.isSuperPage(Catalog.ORIGIN + "/try/store"));
        assertFalse(SuperBack.isSuperPage("https://evil.example/try/super"));
        assertFalse(SuperBack.isSuperPage("http://developing.today/try/super"));
        assertFalse(SuperBack.isSuperPage(""));
        assertFalse(SuperBack.isSuperPage(null));
    }

    @Test
    public void generationLifecycleEnforcesSingleFireAndRejectsStaleTokens() {
        SuperBack coordinator = new SuperBack();
        assertFalse(coordinator.hasPending());
        assertFalse(coordinator.complete(0L));
        assertFalse(coordinator.complete(1L));

        long g1 = coordinator.nextGeneration();
        assertEquals(1L, g1);
        assertTrue(coordinator.hasPending());

        long g2 = coordinator.nextGeneration();
        assertEquals(2L, g2);
        assertTrue(coordinator.hasPending());

        // Stale generation g1 must not complete or clear active g2.
        assertFalse(coordinator.complete(g1));
        assertTrue(coordinator.hasPending());

        // Active generation g2 completes once and clears pending state.
        assertTrue(coordinator.complete(g2));
        assertFalse(coordinator.hasPending());
        assertFalse(coordinator.complete(g2));

        // Cancel clears an active generation and is idempotent.
        long g3 = coordinator.nextGeneration();
        assertEquals(3L, g3);
        coordinator.cancel();
        assertFalse(coordinator.hasPending());
        assertFalse(coordinator.complete(g3));
        coordinator.cancel();
        assertFalse(coordinator.hasPending());
    }
}
