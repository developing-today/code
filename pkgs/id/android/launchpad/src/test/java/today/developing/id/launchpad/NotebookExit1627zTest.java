package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

public final class NotebookExit1627zTest {
    @Test
    public void initialStateIsIdleAndTokensAreStale() {
        NotebookExit exit = new NotebookExit();
        assertTrue(exit.isIdle());
        assertFalse(exit.isChecking());
        assertEquals(0L, exit.generation());
        assertTrue(exit.isStaleToken(0L));
        assertTrue(exit.isStaleToken(-1L));
        assertTrue(exit.isStaleToken(1L));
        assertEquals(NotebookExit.Decision.IGNORE, exit.result(1L, "true"));
    }

    @Test
    public void valueClassificationHelpersHandleCleanDirtyAndMalformedInputs() {
        assertTrue(NotebookExit.isCleanValue("true"));
        assertFalse(NotebookExit.isCleanValue("false"));
        assertFalse(NotebookExit.isCleanValue(null));

        assertTrue(NotebookExit.isExplicitDirtyValue("false"));
        assertFalse(NotebookExit.isExplicitDirtyValue("true"));
        assertFalse(NotebookExit.isExplicitDirtyValue("null"));
        assertFalse(NotebookExit.isExplicitDirtyValue(null));

        assertEquals(NotebookExit.Decision.LEAVE, NotebookExit.classifyValue("true"));
        assertEquals(NotebookExit.Decision.CONFIRM, NotebookExit.classifyValue("false"));
        assertEquals(NotebookExit.Decision.CONFIRM, NotebookExit.classifyValue(null));
        assertEquals(NotebookExit.Decision.CONFIRM, NotebookExit.classifyValue("undefined"));
    }

    @Test
    public void beginResultTimeoutAndCancelTrackCurrentGeneration() {
        NotebookExit exit = new NotebookExit();
        long first = exit.begin();
        assertEquals(1L, first);
        assertFalse(exit.isIdle());
        assertTrue(exit.isCurrentToken(first));
        assertFalse(exit.isStaleToken(first));

        long second = exit.begin();
        assertEquals(2L, second);
        assertTrue(exit.isStaleToken(first));
        assertEquals(NotebookExit.Decision.IGNORE, exit.result(first, "true"));
        assertTrue(exit.isChecking());

        assertEquals(NotebookExit.Decision.LEAVE, exit.result(second, "true"));
        assertTrue(exit.isIdle());
        assertTrue(exit.isStaleToken(second));

        long third = exit.begin();
        assertEquals(NotebookExit.Decision.CONFIRM, exit.timeout(third));
        assertTrue(exit.isIdle());

        long fourth = exit.begin();
        exit.cancel();
        assertTrue(exit.isIdle());
        assertTrue(exit.isStaleToken(fourth));
        assertEquals(NotebookExit.Decision.IGNORE, exit.result(fourth, "true"));
    }
}
