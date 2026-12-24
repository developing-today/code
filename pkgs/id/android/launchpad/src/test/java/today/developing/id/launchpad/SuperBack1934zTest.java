package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.*;

/**
 * Edge-case unit tests for {@link SuperBack} URL matching, JS return-value
 * parsing, and single-fire generation token lifecycle (Lane B 1934z).
 */
public final class SuperBack1934zTest {

    @Test
    public void constantsMatchBoundedOverlayBridgeContract() {
        assertEquals(400L, SuperBack.TIMEOUT_MS);
        assertNotNull(SuperBack.CHECK_SCRIPT);
        assertTrue(SuperBack.CHECK_SCRIPT.contains("window.idSuperHandleBack"));
    }

    @Test
    public void isSuperPageRejectsPrefixCollisionsSchemesAndMalformedUrls() {
        assertTrue(SuperBack.isSuperPage(Catalog.ORIGIN + "/try/super"));
        assertTrue(SuperBack.isSuperPage(Catalog.ORIGIN + "/try/super/"));
        assertTrue(SuperBack.isSuperPage(Catalog.ORIGIN + "/try/super/game/42?mode=coop#top"));

        assertFalse(SuperBack.isSuperPage(Catalog.ORIGIN + "/try/super2"));
        assertFalse(SuperBack.isSuperPage(Catalog.ORIGIN + "/try/super-app/"));
        assertFalse(SuperBack.isSuperPage(Catalog.ORIGIN + "/try/SUPER/"));
        assertFalse(SuperBack.isSuperPage(Catalog.ORIGIN + "/"));
        assertFalse(SuperBack.isSuperPage("javascript:alert(1)"));
        assertFalse(SuperBack.isSuperPage("not a url"));
        assertFalse(SuperBack.isSuperPage("   "));
    }

    @Test
    public void handledRequiresExactLowercaseTrueLiteral() {
        assertTrue(SuperBack.handled("true"));
        assertFalse(SuperBack.handled("TRUE"));
        assertFalse(SuperBack.handled("True"));
        assertFalse(SuperBack.handled(" true "));
        assertFalse(SuperBack.handled("1"));
        assertFalse(SuperBack.handled("undefined"));
        assertFalse(SuperBack.handled("false"));
        assertFalse(SuperBack.handled(null));
    }

    @Test
    public void generationLifecycleIsMonotonicCancelSafeAndSingleFire() {
        SuperBack coordinator = new SuperBack();
        // Cancel when idle is a safe no-op.
        coordinator.cancel();
        assertFalse(coordinator.hasPending());
        assertFalse(coordinator.complete(0L));
        assertFalse(coordinator.complete(-1L));

        long g1 = coordinator.nextGeneration();
        assertEquals(1L, g1);
        assertTrue(coordinator.hasPending());
        // Future generation token must not complete active generation.
        assertFalse(coordinator.complete(g1 + 1L));
        assertTrue(coordinator.hasPending());

        // Cancel invalidates active generation but preserves monotonic counter.
        coordinator.cancel();
        assertFalse(coordinator.hasPending());
        assertFalse(coordinator.complete(g1));

        long g2 = coordinator.nextGeneration();
        assertEquals(2L, g2);
        long g3 = coordinator.nextGeneration();
        assertEquals(3L, g3);
        assertFalse(coordinator.complete(g2));
        assertTrue(coordinator.complete(g3));
        assertFalse(coordinator.hasPending());
        assertFalse(coordinator.complete(g3));
    }
}
