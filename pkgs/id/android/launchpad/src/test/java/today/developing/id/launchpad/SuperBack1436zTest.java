package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

/** Pure-JVM JUnit 4 unit tests for {@link SuperBack} generation and timeout invariants (Lane B 1436z). */
public final class SuperBack1436zTest {

    @Test
    public void exposesExpectedScriptAndTimeoutConstants() {
        assertEquals(400L, SuperBack.TIMEOUT_MS);
        assertTrue(SuperBack.CHECK_SCRIPT.contains("window.idSuperHandleBack"));
        assertTrue(SuperBack.handled("true"));
        assertFalse(SuperBack.handled("false"));
        assertFalse(SuperBack.handled("TRUE"));
        assertFalse(SuperBack.handled(null));
        assertFalse(SuperBack.handled(""));
    }

    @Test
    public void handlesNullAndEmptyUrlsWithoutThrowing() {
        assertFalse(SuperBack.isSuperPage(null));
        assertFalse(SuperBack.isSuperPage(""));
    }

    @Test
    public void enforcesSingleFireMonotonicGenerationTokens() {
        SuperBack coordinator = new SuperBack();
        assertFalse(coordinator.hasPending());
        assertFalse(coordinator.complete(0L));
        assertFalse(coordinator.complete(1L));

        long gen1 = coordinator.nextGeneration();
        assertEquals(1L, gen1);
        assertTrue(coordinator.hasPending());

        // Completing the active generation succeeds once and clears pending state.
        assertTrue(coordinator.complete(gen1));
        assertFalse(coordinator.hasPending());
        assertFalse(coordinator.complete(gen1));
    }

    @Test
    public void rearmingInvalidatesPriorGenerationAndCancelClearsActive() {
        SuperBack coordinator = new SuperBack();
        long gen1 = coordinator.nextGeneration();
        long gen2 = coordinator.nextGeneration();
        assertTrue(gen2 > gen1);
        assertTrue(coordinator.hasPending());

        // Late callback from gen1 must not complete gen2.
        assertFalse(coordinator.complete(gen1));
        assertTrue(coordinator.hasPending());

        // Cancel invalidates gen2 cleanly.
        coordinator.cancel();
        assertFalse(coordinator.hasPending());
        assertFalse(coordinator.complete(gen2));

        long gen3 = coordinator.nextGeneration();
        assertEquals(3L, gen3);
        assertTrue(coordinator.complete(gen3));
        assertFalse(coordinator.hasPending());
    }
}
