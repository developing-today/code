package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.*;

/** Edge-case tests for NotebookFiles picker code cycling, payload limits, and lifecycle idempotency. */
public final class NotebookFiles0952zTest {

    @Test
    public void nextPickerCodeWrapsAcrossFullCycleAndHandlesExtremeIntegers() {
        assertEquals(NotebookFiles.PICKER_MIN, NotebookFiles.nextPickerCode(Integer.MIN_VALUE));
        assertEquals(NotebookFiles.PICKER_MIN, NotebookFiles.nextPickerCode(-1));
        assertEquals(NotebookFiles.PICKER_MIN, NotebookFiles.nextPickerCode(NotebookFiles.PICKER_MIN - 1));
        assertEquals(NotebookFiles.PICKER_MIN + 1, NotebookFiles.nextPickerCode(NotebookFiles.PICKER_MIN));
        assertEquals(NotebookFiles.PICKER_MAX, NotebookFiles.nextPickerCode(NotebookFiles.PICKER_MAX - 1));
        assertEquals(NotebookFiles.PICKER_MIN, NotebookFiles.nextPickerCode(NotebookFiles.PICKER_MAX));
        assertEquals(NotebookFiles.PICKER_MIN, NotebookFiles.nextPickerCode(Integer.MAX_VALUE));

        int span = NotebookFiles.PICKER_MAX - NotebookFiles.PICKER_MIN + 1;
        int code = NotebookFiles.PICKER_MIN;
        for (int i = 0; i < span; i++) {
            assertTrue(code >= NotebookFiles.PICKER_MIN && code <= NotebookFiles.PICKER_MAX);
            code = NotebookFiles.nextPickerCode(code);
        }
        assertEquals(NotebookFiles.PICKER_MIN, code);
    }

    @Test
    public void payloadLimitEnforcesExactBoundary() {
        assertEquals(6 * 1024 * 1024 + 2048, NotebookFiles.MAX_MESSAGE_CHARS);
        assertFalse(NotebookFiles.isPayloadWithinLimit(null));
        assertTrue(NotebookFiles.isPayloadWithinLimit(""));
        assertTrue(NotebookFiles.isPayloadWithinLimit("{\"id\":42,\"action\":\"open\"}"));

        String exact = "a".repeat(NotebookFiles.MAX_MESSAGE_CHARS);
        assertTrue(NotebookFiles.isPayloadWithinLimit(exact));

        String over = "a".repeat(NotebookFiles.MAX_MESSAGE_CHARS + 1);
        assertFalse(NotebookFiles.isPayloadWithinLimit(over));
    }

    @Test
    public void attachDetachAndDestroyAreSafeAndIdempotentWithoutActivity() {
        NotebookFiles files = new NotebookFiles(null);
        assertFalse(files.isDestroyed());

        files.attach(null, null);
        files.attach(null, "https://appassets.androidplatform.net/notebook/");
        assertFalse(files.isDestroyed());

        files.detach();
        files.detach();
        assertFalse(files.isDestroyed());

        assertFalse(files.result(NotebookFiles.PICKER_MIN, -1, null));
        assertFalse(files.result(NotebookFiles.PICKER_MAX, 0, null));

        files.destroy();
        assertTrue(files.isDestroyed());

        files.destroy();
        files.detach();
        files.attach(null, "https://appassets.androidplatform.net/notebook/");
        assertTrue(files.isDestroyed());
        assertFalse(files.result(NotebookFiles.PICKER_MIN, -1, null));
    }
}
