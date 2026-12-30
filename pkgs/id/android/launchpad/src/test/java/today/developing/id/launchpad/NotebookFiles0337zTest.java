package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

/**
 * Pure-JVM contract tests for {@link NotebookFiles} picker request-code range
 * wrapping, payload size limits, and idempotent lifecycle teardown.
 */
public final class NotebookFiles0337zTest {

    @Test
    public void nextPickerCodeStaysStrictlyWithinReservedRange() {
        assertEquals(0x4500, NotebookFiles.PICKER_MIN);
        assertEquals(0x7fff, NotebookFiles.PICKER_MAX);

        assertEquals(NotebookFiles.PICKER_MIN, NotebookFiles.nextPickerCode(0));
        assertEquals(NotebookFiles.PICKER_MIN, NotebookFiles.nextPickerCode(NotebookFiles.PICKER_MIN - 1));
        assertEquals(NotebookFiles.PICKER_MIN + 1, NotebookFiles.nextPickerCode(NotebookFiles.PICKER_MIN));
        assertEquals(NotebookFiles.PICKER_MAX, NotebookFiles.nextPickerCode(NotebookFiles.PICKER_MAX - 1));
        assertEquals(NotebookFiles.PICKER_MIN, NotebookFiles.nextPickerCode(NotebookFiles.PICKER_MAX));
        assertEquals(NotebookFiles.PICKER_MIN, NotebookFiles.nextPickerCode(NotebookFiles.PICKER_MAX + 10));
    }

    @Test
    public void isPayloadWithinLimitEnforcesNullAndMaxMessageCharsBound() {
        assertFalse(NotebookFiles.isPayloadWithinLimit(null));
        assertTrue(NotebookFiles.isPayloadWithinLimit(""));
        assertTrue(NotebookFiles.isPayloadWithinLimit("{\"op\":\"open\"}"));

        char[] exact = new char[NotebookFiles.MAX_MESSAGE_CHARS];
        java.util.Arrays.fill(exact, 'a');
        assertTrue(NotebookFiles.isPayloadWithinLimit(new String(exact)));

        char[] over = new char[NotebookFiles.MAX_MESSAGE_CHARS + 1];
        java.util.Arrays.fill(over, 'a');
        assertFalse(NotebookFiles.isPayloadWithinLimit(new String(over)));
    }

    @Test
    public void detachAndDestroyAreSafeWithoutAttachedActivityOrPort() {
        NotebookFiles files = new NotebookFiles(null);
        assertFalse(files.isDestroyed());

        files.detach();
        assertFalse(files.isDestroyed());

        files.destroy();
        assertTrue(files.isDestroyed());

        files.destroy();
        assertTrue(files.isDestroyed());
    }
}
