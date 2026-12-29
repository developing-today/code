package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.*;

public class SuperBack0048zTest {
    @Test
    public void handlesResultParsingAndRejectsInvalidSuperUrls() {
        assertEquals(400L, SuperBack.TIMEOUT_MS);
        assertTrue(SuperBack.CHECK_SCRIPT.contains("idSuperHandleBack"));

        assertTrue(SuperBack.handled("true"));
        assertFalse(SuperBack.handled("false"));
        assertFalse(SuperBack.handled("TRUE"));
        assertFalse(SuperBack.handled("1"));
        assertFalse(SuperBack.handled(""));
        assertFalse(SuperBack.handled(null));

        assertFalse(SuperBack.isSuperPage(null));
        assertFalse(SuperBack.isSuperPage(""));
        assertFalse(SuperBack.isSuperPage("http://developing.today/try/super"));
        assertFalse(SuperBack.isSuperPage("https://evil.example/try/super"));
        assertFalse(SuperBack.isSuperPage("https://evil.example/try/super/app"));
    }

    @Test
    public void enforcesSingleFireMonotonicGenerationAndCancelSemantics() {
        SuperBack back = new SuperBack();
        assertFalse(back.hasPending());
        assertFalse(back.complete(0));
        assertFalse(back.complete(1));

        long g1 = back.nextGeneration();
        assertEquals(1L, g1);
        assertTrue(back.hasPending());

        // Completing twice only succeeds on the first call.
        assertTrue(back.complete(g1));
        assertFalse(back.hasPending());
        assertFalse(back.complete(g1));

        // Issuing a newer generation invalidates the earlier token.
        long g2 = back.nextGeneration();
        long g3 = back.nextGeneration();
        assertEquals(2L, g2);
        assertEquals(3L, g3);
        assertTrue(back.hasPending());
        assertFalse(back.complete(g2));
        assertTrue(back.hasPending());

        // Cancel clears pending state and prevents late completion.
        back.cancel();
        assertFalse(back.hasPending());
        assertFalse(back.complete(g3));

        // Subsequent generation still advances monotonically.
        long g4 = back.nextGeneration();
        assertEquals(4L, g4);
        assertTrue(back.complete(g4));
    }
}
