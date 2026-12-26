package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

public final class NotebookExit2140zTest {
    @Test
    public void cleanScriptChecksSurfaceAndUnsavedDataset() {
        assertTrue(NotebookExit.CLEAN.contains("getElementById('surface')"));
        assertTrue(NotebookExit.CLEAN.contains("dataset.unsaved !== 'true'"));
    }

    @Test
    public void valueClassificationIsStrictBooleanString() {
        assertTrue(NotebookExit.isCleanValue("true"));
        assertFalse(NotebookExit.isCleanValue("TRUE"));
        assertFalse(NotebookExit.isCleanValue("true "));
        assertFalse(NotebookExit.isCleanValue("false"));
        assertFalse(NotebookExit.isCleanValue(null));

        assertTrue(NotebookExit.isExplicitDirtyValue("false"));
        assertFalse(NotebookExit.isExplicitDirtyValue("FALSE"));
        assertFalse(NotebookExit.isExplicitDirtyValue("true"));
        assertFalse(NotebookExit.isExplicitDirtyValue(null));

        assertEquals(NotebookExit.Decision.LEAVE, NotebookExit.classifyValue("true"));
        assertEquals(NotebookExit.Decision.CONFIRM, NotebookExit.classifyValue("false"));
        assertEquals(NotebookExit.Decision.CONFIRM, NotebookExit.classifyValue("null"));
        assertEquals(NotebookExit.Decision.CONFIRM, NotebookExit.classifyValue(""));
        assertEquals(NotebookExit.Decision.CONFIRM, NotebookExit.classifyValue(null));
    }

    @Test
    public void beginAndResultRejectStaleDuplicateAndZeroTokens() {
        NotebookExit exit = new NotebookExit();
        assertTrue(exit.isIdle());
        assertFalse(exit.isChecking());
        assertEquals(0L, exit.generation());
        assertTrue(exit.isStaleToken(0L));
        assertEquals(NotebookExit.Decision.IGNORE, exit.result(0L, "true"));

        long t1 = exit.begin();
        assertEquals(1L, t1);
        assertTrue(exit.isChecking());
        assertFalse(exit.isIdle());
        assertTrue(exit.isCurrentToken(t1));
        assertTrue(exit.isStaleToken(0L));
        assertTrue(exit.isStaleToken(-1L));

        long t2 = exit.begin();
        assertEquals(2L, t2);
        assertTrue(exit.isStaleToken(t1));
        assertTrue(exit.isCurrentToken(t2));
        assertEquals(NotebookExit.Decision.IGNORE, exit.result(t1, "true"));
        assertTrue(exit.isChecking());

        assertEquals(NotebookExit.Decision.LEAVE, exit.result(t2, "true"));
        assertTrue(exit.isIdle());
        assertTrue(exit.isStaleToken(t2));
        assertEquals(NotebookExit.Decision.IGNORE, exit.result(t2, "false"));
    }

    @Test
    public void timeoutConfirmsActiveAndCancelInvalidatesGeneration() {
        NotebookExit exit = new NotebookExit();
        long t1 = exit.begin();
        assertEquals(NotebookExit.Decision.CONFIRM, exit.timeout(t1));
        assertTrue(exit.isIdle());
        assertEquals(NotebookExit.Decision.IGNORE, exit.timeout(t1));

        long t2 = exit.begin();
        exit.cancel();
        assertTrue(exit.isIdle());
        assertEquals(t2 + 1L, exit.generation());
        assertEquals(NotebookExit.Decision.IGNORE, exit.result(t2, "true"));
        assertEquals(NotebookExit.Decision.IGNORE, exit.timeout(t2));
    }
}
