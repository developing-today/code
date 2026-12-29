package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

public final class NotebookExit1547zTest {

    @Test
    public void cleanScriptTargetsSurfaceUnsavedDataset() {
        assertTrue(NotebookExit.CLEAN.contains("document.getElementById('surface')"));
        assertTrue(NotebookExit.CLEAN.contains("dataset.unsaved !== 'true'"));
    }

    @Test
    public void valueClassificationRequiresStrictTrueStringToLeave() {
        assertTrue(NotebookExit.isCleanValue("true"));
        assertFalse(NotebookExit.isCleanValue("false"));
        assertFalse(NotebookExit.isCleanValue("TRUE"));
        assertFalse(NotebookExit.isCleanValue("1"));
        assertFalse(NotebookExit.isCleanValue(null));

        assertTrue(NotebookExit.isExplicitDirtyValue("false"));
        assertFalse(NotebookExit.isExplicitDirtyValue("true"));
        assertFalse(NotebookExit.isExplicitDirtyValue(null));

        assertEquals(NotebookExit.Decision.LEAVE, NotebookExit.classifyValue("true"));
        assertEquals(NotebookExit.Decision.CONFIRM, NotebookExit.classifyValue("false"));
        assertEquals(NotebookExit.Decision.CONFIRM, NotebookExit.classifyValue("null"));
        assertEquals(NotebookExit.Decision.CONFIRM, NotebookExit.classifyValue(""));
        assertEquals(NotebookExit.Decision.CONFIRM, NotebookExit.classifyValue(null));
    }

    @Test
    public void initialStateAndCleanResultTransitionBackToIdle() {
        NotebookExit exit = new NotebookExit();
        assertTrue(exit.isIdle());
        assertFalse(exit.isChecking());
        assertEquals(0L, exit.generation());
        assertFalse(exit.isCurrentToken(0L));
        assertTrue(exit.isStaleToken(0L));
        assertTrue(exit.isStaleToken(-1L));

        long token = exit.begin();
        assertEquals(1L, token);
        assertEquals(1L, exit.generation());
        assertTrue(exit.isChecking());
        assertFalse(exit.isIdle());
        assertTrue(exit.isCurrentToken(token));
        assertFalse(exit.isStaleToken(token));

        assertEquals(NotebookExit.Decision.LEAVE, exit.result(token, "true"));
        assertTrue(exit.isIdle());
        assertFalse(exit.isChecking());
        assertFalse(exit.isCurrentToken(token));
        assertTrue(exit.isStaleToken(token));

        // Duplicate delivery of the same token must be ignored.
        assertEquals(NotebookExit.Decision.IGNORE, exit.result(token, "true"));
    }

    @Test
    public void dirtyAndTimeoutResultsRequireConfirmation() {
        NotebookExit exit = new NotebookExit();

        long first = exit.begin();
        assertEquals(NotebookExit.Decision.CONFIRM, exit.result(first, "false"));
        assertTrue(exit.isIdle());

        long second = exit.begin();
        assertEquals(2L, second);
        assertEquals(NotebookExit.Decision.CONFIRM, exit.timeout(second));
        assertTrue(exit.isIdle());
        assertEquals(NotebookExit.Decision.IGNORE, exit.timeout(second));
    }

    @Test
    public void supersededAndCancelledTokensAreIgnoredWithoutDisturbingActiveCheck() {
        NotebookExit exit = new NotebookExit();

        long first = exit.begin();
        long second = exit.begin();
        assertEquals(2L, second);
        assertTrue(exit.isStaleToken(first));
        assertTrue(exit.isCurrentToken(second));

        // Late callback from first check must not terminate the second check.
        assertEquals(NotebookExit.Decision.IGNORE, exit.result(first, "true"));
        assertEquals(NotebookExit.Decision.IGNORE, exit.timeout(first));
        assertTrue(exit.isChecking());
        assertTrue(exit.isCurrentToken(second));

        // Cancel invalidates the active check and advances generation.
        exit.cancel();
        assertTrue(exit.isIdle());
        assertFalse(exit.isChecking());
        assertEquals(3L, exit.generation());
        assertEquals(NotebookExit.Decision.IGNORE, exit.result(second, "true"));
        assertEquals(NotebookExit.Decision.IGNORE, exit.timeout(second));
    }
}
