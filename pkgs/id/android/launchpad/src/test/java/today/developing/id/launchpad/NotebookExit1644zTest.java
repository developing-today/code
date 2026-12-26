package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

/**
 * Pure-JVM JUnit 4 unit tests for {@link NotebookExit} generation tokens,
 * clean/dirty classification, timeout confirmation, and stale callback rejection (Refs #5199).
 */
public final class NotebookExit1644zTest {

    @Test
    public void cleanScriptAndValueClassificationFailClosedToConfirm() {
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
    public void staleTimedOutAndCancelledCallbacksCannotDismissEditor() {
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

        // Clean result leaves and returns to idle; duplicate callback is ignored.
        assertEquals(NotebookExit.Decision.LEAVE, exit.result(t1, "true"));
        assertTrue(exit.isIdle());
        assertEquals(NotebookExit.Decision.IGNORE, exit.result(t1, "true"));

        // Timeout requires confirmation and ignores any subsequent late "true".
        long t2 = exit.begin();
        assertEquals(2L, t2);
        assertEquals(NotebookExit.Decision.CONFIRM, exit.timeout(t2));
        assertTrue(exit.isIdle());
        assertEquals(NotebookExit.Decision.IGNORE, exit.result(t2, "true"));

        // Cancel advances generation so pending callback is ignored.
        long t3 = exit.begin();
        assertEquals(3L, t3);
        exit.cancel();
        assertTrue(exit.isIdle());
        assertEquals(4L, exit.generation());
        assertEquals(NotebookExit.Decision.IGNORE, exit.result(t3, "true"));
    }
}
