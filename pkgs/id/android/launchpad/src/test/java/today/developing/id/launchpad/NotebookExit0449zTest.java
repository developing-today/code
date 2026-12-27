package today.developing.id.launchpad;

import org.junit.Test;
import static org.junit.Assert.*;

public final class NotebookExit0449zTest {
    @Test
    public void valueClassificationRequiresExactBooleanStrings() {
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
    public void beginResultAndStaleTokenLifecycle() {
        NotebookExit exit = new NotebookExit();
        assertTrue(exit.isIdle());
        assertFalse(exit.isChecking());
        assertEquals(0L, exit.generation());
        assertTrue(exit.isStaleToken(0L));

        long t1 = exit.begin();
        assertEquals(1L, t1);
        assertTrue(exit.isChecking());
        assertTrue(exit.isCurrentToken(t1));
        assertFalse(exit.isStaleToken(t1));

        long t2 = exit.begin();
        assertEquals(2L, t2);
        assertTrue(exit.isStaleToken(t1));
        assertEquals(NotebookExit.Decision.IGNORE, exit.result(t1, "true"));
        assertTrue(exit.isChecking());

        assertEquals(NotebookExit.Decision.LEAVE, exit.result(t2, "true"));
        assertTrue(exit.isIdle());
        assertEquals(NotebookExit.Decision.IGNORE, exit.result(t2, "true"));
    }

    @Test
    public void timeoutAndCancelPreventStaleNavigation() {
        NotebookExit exit = new NotebookExit();
        long t1 = exit.begin();
        assertEquals(NotebookExit.Decision.CONFIRM, exit.timeout(t1));
        assertTrue(exit.isIdle());

        long t2 = exit.begin();
        long beforeCancel = exit.generation();
        exit.cancel();
        assertTrue(exit.isIdle());
        assertEquals(beforeCancel + 1L, exit.generation());
        assertEquals(NotebookExit.Decision.IGNORE, exit.result(t2, "true"));
        assertEquals(NotebookExit.Decision.IGNORE, exit.timeout(t2));
    }
}
