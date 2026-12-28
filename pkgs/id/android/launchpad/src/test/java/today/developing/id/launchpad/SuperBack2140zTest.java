package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

public final class SuperBack2140zTest {
    @Test
    public void constantsAndScriptReferenceSuperHandler() {
        assertEquals(400L, SuperBack.TIMEOUT_MS);
        assertTrue(SuperBack.CHECK_SCRIPT.contains("window.idSuperHandleBack"));
    }

    @Test
    public void isSuperPageMatchesExactOriginAndPathBoundaries() {
        assertTrue(SuperBack.isSuperPage(Catalog.ORIGIN + "/try/super"));
        assertTrue(SuperBack.isSuperPage(Catalog.ORIGIN + "/try/super/"));
        assertTrue(SuperBack.isSuperPage(Catalog.ORIGIN + "/try/super/index.html?tab=1#hash"));

        assertFalse(SuperBack.isSuperPage(null));
        assertFalse(SuperBack.isSuperPage(""));
        assertFalse(SuperBack.isSuperPage(Catalog.ORIGIN + "/try/superman"));
        assertFalse(SuperBack.isSuperPage(Catalog.ORIGIN + "/try/pages/"));
        assertFalse(SuperBack.isSuperPage("https://evil.example/try/super"));
        assertFalse(SuperBack.isSuperPage("http://developing.today/try/super"));
    }

    @Test
    public void handledMatchesExactLowercaseTrueOnly() {
        assertTrue(SuperBack.handled("true"));
        assertFalse(SuperBack.handled("false"));
        assertFalse(SuperBack.handled("TRUE"));
        assertFalse(SuperBack.handled(" true"));
        assertFalse(SuperBack.handled("1"));
        assertFalse(SuperBack.handled(""));
        assertFalse(SuperBack.handled(null));
    }

    @Test
    public void generationTokensAreSingleFireAndCancelSafe() {
        SuperBack back = new SuperBack();
        assertFalse(back.hasPending());
        assertFalse(back.complete(0L));
        assertFalse(back.complete(1L));

        long g1 = back.nextGeneration();
        assertEquals(1L, g1);
        assertTrue(back.hasPending());

        long g2 = back.nextGeneration();
        assertEquals(2L, g2);
        assertFalse(back.complete(g1));
        assertTrue(back.hasPending());

        assertTrue(back.complete(g2));
        assertFalse(back.hasPending());
        assertFalse(back.complete(g2));

        long g3 = back.nextGeneration();
        assertEquals(3L, g3);
        back.cancel();
        assertFalse(back.hasPending());
        assertFalse(back.complete(g3));
    }
}
