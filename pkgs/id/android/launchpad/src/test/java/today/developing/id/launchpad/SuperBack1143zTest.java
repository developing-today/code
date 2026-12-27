package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

public final class SuperBack1143zTest {

    @Test
    public void constantsAndHandledPredicateMatchContract() {
        assertEquals(400L, SuperBack.TIMEOUT_MS);
        assertTrue(SuperBack.CHECK_SCRIPT.contains("window.idSuperHandleBack"));

        assertTrue(SuperBack.handled("true"));
        assertFalse(SuperBack.handled("false"));
        assertFalse(SuperBack.handled("TRUE"));
        assertFalse(SuperBack.handled(" true "));
        assertFalse(SuperBack.handled(""));
        assertFalse(SuperBack.handled(null));
    }

    @Test
    public void isSuperPageAcceptsCanonicalSameOriginPathsAndRejectsSpoofs() {
        assertTrue(SuperBack.isSuperPage(CatalogRouting.ORIGIN + "/try/super"));
        assertTrue(SuperBack.isSuperPage(CatalogRouting.ORIGIN + "/try/super/"));
        assertTrue(SuperBack.isSuperPage(CatalogRouting.ORIGIN + "/try/super/?app=pong#view"));
        assertTrue(SuperBack.isSuperPage(CatalogRouting.ORIGIN + "/try/super/room/42"));

        assertFalse(SuperBack.isSuperPage(null));
        assertFalse(SuperBack.isSuperPage(""));
        assertFalse(SuperBack.isSuperPage(CatalogRouting.ORIGIN + "/try/superx"));
        assertFalse(SuperBack.isSuperPage(CatalogRouting.ORIGIN + "/try/store/"));
        assertFalse(SuperBack.isSuperPage("http://id-launchpad.developing-today.workers.dev/try/super/"));
        assertFalse(SuperBack.isSuperPage("https://evil.example/try/super/"));
    }

    @Test
    public void generationTokenIsMonotonicSingleFireAndCancelSafe() {
        SuperBack back = new SuperBack();
        assertFalse(back.hasPending());
        assertFalse(back.complete(0));
        assertFalse(back.complete(1));

        long g1 = back.nextGeneration();
        assertEquals(1L, g1);
        assertTrue(back.hasPending());

        // Advancing to g2 supersedes g1.
        long g2 = back.nextGeneration();
        assertEquals(2L, g2);
        assertFalse(back.complete(g1));
        assertTrue(back.hasPending());

        // Completing g2 fires once and clears pending.
        assertTrue(back.complete(g2));
        assertFalse(back.hasPending());
        assertFalse(back.complete(g2));

        // Cancelling invalidates an active generation, and nextGeneration re-arms monotonically.
        long g3 = back.nextGeneration();
        assertEquals(3L, g3);
        back.cancel();
        assertFalse(back.hasPending());
        assertFalse(back.complete(g3));

        long g4 = back.nextGeneration();
        assertEquals(4L, g4);
        assertTrue(back.complete(g4));
    }
}
