package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

public final class NotebookExit0732zTest {

    @Test
    public void staticValueClassifiersTreatOnlyLiteralTrueAsClean() {
        assertTrue(NotebookExit.CLEAN.contains("unsaved"));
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
    public void tokenLifecycleRejectsStaleCallbacksAndDoubleCompletion() {
        NotebookExit exit = new NotebookExit();
        assertTrue(exit.isIdle());
        assertFalse(exit.isChecking());
        assertEquals(0L, exit.generation());
        assertFalse(exit.isCurrentToken(0L));
        assertTrue(exit.isStaleToken(0L));

        long first = exit.begin();
        assertEquals(1L, first);
        assertTrue(exit.isChecking());
        assertFalse(exit.isIdle());
        assertTrue(exit.isCurrentToken(first));
        assertFalse(exit.isStaleToken(first));
        assertTrue(exit.isStaleToken(first + 1L));

        assertEquals(NotebookExit.Decision.IGNORE, exit.result(first + 1L, "true"));
        assertTrue(exit.isChecking());

        assertEquals(NotebookExit.Decision.LEAVE, exit.result(first, "true"));
        assertTrue(exit.isIdle());
        assertTrue(exit.isStaleToken(first));
        assertEquals(NotebookExit.Decision.IGNORE, exit.result(first, "false"));
    }

    @Test
    public void timeoutAndCancelInvalidateInFlightTokens() {
        NotebookExit exit = new NotebookExit();
        long t1 = exit.begin();
        assertEquals(NotebookExit.Decision.CONFIRM, exit.timeout(t1));
        assertTrue(exit.isIdle());
        assertEquals(NotebookExit.Decision.IGNORE, exit.timeout(t1));

        long t2 = exit.begin();
        long t3 = exit.begin();
        assertEquals(NotebookExit.Decision.IGNORE, exit.result(t2, "true"));
        assertTrue(exit.isCurrentToken(t3));

        exit.cancel();
        assertTrue(exit.isIdle());
        assertTrue(exit.isStaleToken(t3));
        assertEquals(NotebookExit.Decision.IGNORE, exit.result(t3, "true"));
        assertEquals(NotebookExit.Decision.IGNORE, exit.timeout(t3));
        assertTrue(exit.generation() > t3);
    }
}
