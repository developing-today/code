package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

public final class NotebookFiles0752zTest {

    @Test
    public void nextPickerCodeIncrementsWithinRangeAndWrapsAtBounds() {
        assertEquals(NotebookFiles.PICKER_MIN, NotebookFiles.nextPickerCode(0));
        assertEquals(NotebookFiles.PICKER_MIN, NotebookFiles.nextPickerCode(NotebookFiles.PICKER_MIN - 1));
        assertEquals(NotebookFiles.PICKER_MIN + 1, NotebookFiles.nextPickerCode(NotebookFiles.PICKER_MIN));
        assertEquals(NotebookFiles.PICKER_MAX, NotebookFiles.nextPickerCode(NotebookFiles.PICKER_MAX - 1));
        assertEquals(NotebookFiles.PICKER_MIN, NotebookFiles.nextPickerCode(NotebookFiles.PICKER_MAX));
        assertEquals(NotebookFiles.PICKER_MIN, NotebookFiles.nextPickerCode(NotebookFiles.PICKER_MAX + 10));
    }

    @Test
    public void isPayloadWithinLimitEnforcesNullAndMaxCharBound() {
        assertFalse(NotebookFiles.isPayloadWithinLimit(null));
        assertTrue(NotebookFiles.isPayloadWithinLimit(""));
        assertTrue(NotebookFiles.isPayloadWithinLimit("{\"id\":1}"));

        char[] atLimit = new char[NotebookFiles.MAX_MESSAGE_CHARS];
        assertTrue(NotebookFiles.isPayloadWithinLimit(new String(atLimit)));

        char[] overLimit = new char[NotebookFiles.MAX_MESSAGE_CHARS + 1];
        assertFalse(NotebookFiles.isPayloadWithinLimit(new String(overLimit)));
    }

    @Test
    public void destroyLifecycleMarksDestroyedAndIgnoresStrayResults() {
        NotebookFiles files = new NotebookFiles(null);
        assertFalse(files.isDestroyed());
        assertFalse(files.result(NotebookFiles.PICKER_MIN, 0, null));

        files.detach();
        assertFalse(files.isDestroyed());

        files.destroy();
        assertTrue(files.isDestroyed());
        assertFalse(files.result(NotebookFiles.PICKER_MIN, 0, null));
    }
}
