package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

public final class SuperBack1040zTest {

    @Test
    public void isSuperPageMatchesOnlySameOriginSuperPaths() {
        assertTrue(SuperBack.isSuperPage(Catalog.ORIGIN + "/try/super"));
        assertTrue(SuperBack.isSuperPage(Catalog.ORIGIN + "/try/super/"));
        assertTrue(SuperBack.isSuperPage(Catalog.ORIGIN + "/try/super/app?id=checklist"));

        assertFalse(SuperBack.isSuperPage(Catalog.ORIGIN + "/try/superhero"));
        assertFalse(SuperBack.isSuperPage(Catalog.ORIGIN + "/try/player"));
        assertFalse(SuperBack.isSuperPage("https://evil.example/try/super"));
        assertFalse(SuperBack.isSuperPage("http://developing.today/try/super"));
        assertFalse(SuperBack.isSuperPage(""));
        assertFalse(SuperBack.isSuperPage(null));
    }

    @Test
    public void handledMatchesExactJsTrueStringOnly() {
        assertTrue(SuperBack.handled("true"));
        assertFalse(SuperBack.handled("TRUE"));
        assertFalse(SuperBack.handled("false"));
        assertFalse(SuperBack.handled("null"));
        assertFalse(SuperBack.handled(""));
        assertFalse(SuperBack.handled(null));
        assertTrue(SuperBack.CHECK_SCRIPT.contains("window.idSuperHandleBack"));
        assertEquals(400L, SuperBack.TIMEOUT_MS);
    }

    @Test
    public void generationTokensAreMonotonicAndSingleFire() {
        SuperBack back = new SuperBack();
        assertFalse(back.hasPending());
        assertFalse(back.complete(0));
        assertFalse(back.complete(1));

        long g1 = back.nextGeneration();
        assertEquals(1L, g1);
        assertTrue(back.hasPending());

        // Superseding g1 with g2 invalidates g1.
        long g2 = back.nextGeneration();
        assertEquals(2L, g2);
        assertFalse(back.complete(g1));
        assertTrue(back.hasPending());

        // Completing g2 fires once and clears pending state.
        assertTrue(back.complete(g2));
        assertFalse(back.hasPending());
        assertFalse(back.complete(g2));

        // Cancel clears pending token and prevents completion.
        long g3 = back.nextGeneration();
        assertEquals(3L, g3);
        back.cancel();
        assertFalse(back.hasPending());
        assertFalse(back.complete(g3));
    }
}
