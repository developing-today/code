package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

public final class NotebookFiles1140zTest {

    @Test
    public void pickerCodeRangeIsDisjointFromAppDownloadsAndPositive() {
        assertEquals(0x4500, NotebookFiles.PICKER_MIN);
        assertEquals(0x7fff, NotebookFiles.PICKER_MAX);
        assertTrue(NotebookFiles.PICKER_MIN > 0x44ff);
        assertTrue(NotebookFiles.PICKER_MAX > NotebookFiles.PICKER_MIN);
    }

    @Test
    public void nextPickerCodeClampsExtremeIntsAndStepsLinearly() {
        assertEquals(NotebookFiles.PICKER_MIN, NotebookFiles.nextPickerCode(Integer.MIN_VALUE));
        assertEquals(NotebookFiles.PICKER_MIN, NotebookFiles.nextPickerCode(-1));
        assertEquals(NotebookFiles.PICKER_MIN, NotebookFiles.nextPickerCode(0x44ff));
        assertEquals(0x4501, NotebookFiles.nextPickerCode(0x4500));
        assertEquals(0x7ffe, NotebookFiles.nextPickerCode(0x7ffd));
        assertEquals(0x7fff, NotebookFiles.nextPickerCode(0x7ffe));
        assertEquals(NotebookFiles.PICKER_MIN, NotebookFiles.nextPickerCode(0x7fff));
        assertEquals(NotebookFiles.PICKER_MIN, NotebookFiles.nextPickerCode(Integer.MAX_VALUE));
    }

    @Test
    public void payloadLimitMatchesExactConstantAndChecksAdjacentLengths() {
        assertEquals(6 * 1024 * 1024 + 2048, NotebookFiles.MAX_MESSAGE_CHARS);
        assertFalse(NotebookFiles.isPayloadWithinLimit(null));
        assertTrue(NotebookFiles.isPayloadWithinLimit(""));

        char[] below = new char[NotebookFiles.MAX_MESSAGE_CHARS - 1];
        assertTrue(NotebookFiles.isPayloadWithinLimit(new String(below)));

        char[] exact = new char[NotebookFiles.MAX_MESSAGE_CHARS];
        assertTrue(NotebookFiles.isPayloadWithinLimit(new String(exact)));

        char[] above = new char[NotebookFiles.MAX_MESSAGE_CHARS + 1];
        assertFalse(NotebookFiles.isPayloadWithinLimit(new String(above)));
    }

    @Test
    public void nullActivityAttachDetachDestroyAndResultAreIdempotent() {
        NotebookFiles files = new NotebookFiles(null);
        assertFalse(files.isDestroyed());

        files.attach(null, null);
        files.attach(null, "https://example.com/not-a-notebook");
        assertFalse(files.result(NotebookFiles.PICKER_MIN, -1, null));
        assertFalse(files.result(NotebookFiles.PICKER_MAX, 0, null));

        files.detach();
        files.detach();
        assertFalse(files.isDestroyed());

        files.destroy();
        files.destroy();
        assertTrue(files.isDestroyed());

        files.attach(null, "https://appassets.androidplatform.net/try/notebook/");
        assertFalse(files.result(NotebookFiles.PICKER_MIN, -1, null));
    }
}
