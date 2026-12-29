package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.*;

public class NotebookExit0048zTest {
    @Test
    public void classifiesCleanDirtyAndFallbackValues() {
        assertTrue(NotebookExit.CLEAN.contains("dataset.unsaved"));

        assertTrue(NotebookExit.isCleanValue("true"));
        assertFalse(NotebookExit.isCleanValue("false"));
        assertFalse(NotebookExit.isCleanValue("TRUE"));
        assertFalse(NotebookExit.isCleanValue(null));

        assertTrue(NotebookExit.isExplicitDirtyValue("false"));
        assertFalse(NotebookExit.isExplicitDirtyValue("true"));
        assertFalse(NotebookExit.isExplicitDirtyValue(null));

        assertEquals(NotebookExit.Decision.LEAVE, NotebookExit.classifyValue("true"));
        assertEquals(NotebookExit.Decision.CONFIRM, NotebookExit.classifyValue("false"));
        assertEquals(NotebookExit.Decision.CONFIRM, NotebookExit.classifyValue("null"));
        assertEquals(NotebookExit.Decision.CONFIRM, NotebookExit.classifyValue(null));
    }

    @Test
    public void enforcesGenerationTokensTimeoutsAndCancelIsolation() {
        NotebookExit exit = new NotebookExit();
        assertTrue(exit.isIdle());
        assertFalse(exit.isChecking());
        assertEquals(0L, exit.generation());
        assertTrue(exit.isStaleToken(0L));
        assertEquals(NotebookExit.Decision.IGNORE, exit.result(1L, "true"));

        long t1 = exit.begin();
        assertEquals(1L, t1);
        assertTrue(exit.isChecking());
        assertFalse(exit.isIdle());
        assertTrue(exit.isCurrentToken(t1));
        assertFalse(exit.isStaleToken(t1));

        // Starting a second check invalidates the earlier token.
        long t2 = exit.begin();
        assertEquals(2L, t2);
        assertTrue(exit.isStaleToken(t1));
        assertEquals(NotebookExit.Decision.IGNORE, exit.result(t1, "true"));
        assertTrue(exit.isChecking());

        // Timeout on active token requests confirmation and returns to idle.
        assertEquals(NotebookExit.Decision.CONFIRM, exit.timeout(t2));
        assertTrue(exit.isIdle());
        assertEquals(NotebookExit.Decision.IGNORE, exit.result(t2, "true"));

        // Clean result leaves and cancel invalidates an in-flight check.
        long t3 = exit.begin();
        assertEquals(NotebookExit.Decision.LEAVE, exit.result(t3, "true"));
        assertTrue(exit.isIdle());

        long t4 = exit.begin();
        exit.cancel();
        assertTrue(exit.isIdle());
        assertTrue(exit.isStaleToken(t4));
        assertEquals(NotebookExit.Decision.IGNORE, exit.result(t4, "true"));
    }
}
