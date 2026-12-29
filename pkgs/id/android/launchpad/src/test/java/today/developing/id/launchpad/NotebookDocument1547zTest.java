package today.developing.id.launchpad;

import org.json.JSONObject;
import org.junit.Test;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

public final class NotebookDocument1547zTest {

    @Test
    public void formatMimeAndSizeLimitHelpersCoverSupportedAndBoundaryValues() {
        assertEquals("id.notebook.files/v1", NotebookDocument.PROTOCOL);

        assertEquals("application/x-ipynb+json", NotebookDocument.mimeForFormat("ipynb"));
        assertEquals("text/html", NotebookDocument.mimeForFormat("html"));
        assertEquals("text/x-roc", NotebookDocument.mimeForFormat("roc"));
        assertNull(NotebookDocument.mimeForFormat("md"));
        assertNull(NotebookDocument.mimeForFormat("IPYNB"));
        assertNull(NotebookDocument.mimeForFormat(null));

        assertTrue(NotebookDocument.isSupportedFormat("ipynb"));
        assertTrue(NotebookDocument.isSupportedFormat("html"));
        assertTrue(NotebookDocument.isSupportedFormat("roc"));
        assertFalse(NotebookDocument.isSupportedFormat("txt"));
        assertFalse(NotebookDocument.isSupportedFormat(null));

        assertEquals("ipynb", NotebookDocument.formatForMime("application/x-ipynb+json"));
        assertEquals("html", NotebookDocument.formatForMime("text/html"));
        assertEquals("roc", NotebookDocument.formatForMime("text/x-roc"));
        assertNull(NotebookDocument.formatForMime("application/json"));
        assertNull(NotebookDocument.formatForMime(null));

        assertFalse(NotebookDocument.withinImportLimit(-1));
        assertTrue(NotebookDocument.withinImportLimit(0));
        assertTrue(NotebookDocument.withinImportLimit(256 * 1024));
        assertFalse(NotebookDocument.withinImportLimit(256 * 1024 + 1));

        assertFalse(NotebookDocument.withinExportLimit(-1));
        assertTrue(NotebookDocument.withinExportLimit(0));
        assertTrue(NotebookDocument.withinExportLimit(1024 * 1024));
        assertFalse(NotebookDocument.withinExportLimit(1024 * 1024 + 1));
    }

    @Test
    public void sanitizeStemStripsMatchingExtensionAndRejectsUnsafeNames() {
        assertEquals("Notebook", NotebookDocument.sanitizeStem(null, "ipynb"));
        assertEquals("Scratch Pad", NotebookDocument.sanitizeStem("Scratch Pad.IPYNB", "ipynb"));
        assertEquals("demo_01-v2", NotebookDocument.sanitizeStem("demo_01-v2.roc", "roc"));
        assertEquals("Trailing", NotebookDocument.sanitizeStem("Trailing   ", "html"));

        // Path traversal, slashes, leading punctuation, and >80 char stems fall back to Notebook.
        assertEquals("Notebook", NotebookDocument.sanitizeStem("../secret", "roc"));
        assertEquals("Notebook", NotebookDocument.sanitizeStem("dir/file", "html"));
        assertEquals("Notebook", NotebookDocument.sanitizeStem(" leading", "ipynb"));
        assertEquals("Notebook", NotebookDocument.sanitizeStem(".hidden", "ipynb"));

        StringBuilder tooLong = new StringBuilder();
        for (int i = 0; i < 81; i++) tooLong.append('a');
        assertEquals("Notebook", NotebookDocument.sanitizeStem(tooLong.toString(), "roc"));
    }

    @Test
    public void requestIdAcceptsOnlyPositiveIntegers() throws Exception {
        assertEquals(0, NotebookDocument.requestId(null));
        assertEquals(0, NotebookDocument.requestId(new JSONObject()));
        assertEquals(0, NotebookDocument.requestId(new JSONObject().put("id", 0)));
        assertEquals(0, NotebookDocument.requestId(new JSONObject().put("id", -5)));
        assertEquals(0, NotebookDocument.requestId(new JSONObject().put("id", "7")));
        assertEquals(12, NotebookDocument.requestId(new JSONObject().put("id", 12)));
    }

    @Test
    public void parseHandlesOpenAndSaveRequestsAndRejectsMalformedPayloads() throws Exception {
        NotebookDocument open = NotebookDocument.parse(new JSONObject()
                .put("id", 7)
                .put("action", "open"));
        assertEquals(7, open.id);
        assertTrue(open.isOpen());
        assertTrue(open.isOpenRequest());
        assertFalse(open.isSave());
        assertFalse(open.isSaveRequest());
        assertEquals(0, open.byteLength());
        assertNull(open.name);
        assertNull(open.mime);
        assertNull(open.bytes);

        NotebookDocument saveNamed = NotebookDocument.parse(new JSONObject()
                .put("id", 8)
                .put("action", "save")
                .put("format", "roc")
                .put("name", "My App.roc")
                .put("text", "app [main] {}"));
        assertEquals(8, saveNamed.id);
        assertTrue(saveNamed.isSave());
        assertTrue(saveNamed.isSaveRequest());
        assertFalse(saveNamed.isOpen());
        assertFalse(saveNamed.isOpenRequest());
        assertEquals("My App.roc", saveNamed.name);
        assertEquals("text/x-roc", saveNamed.mime);
        assertArrayEquals("app [main] {}".getBytes(StandardCharsets.UTF_8), saveNamed.bytes);
        assertEquals(13, saveNamed.byteLength());

        NotebookDocument saveUnnamed = NotebookDocument.parse(new JSONObject()
                .put("id", 9)
                .put("action", "save")
                .put("format", "html")
                .put("text", "<p>hi</p>"));
        assertEquals("Notebook.html", saveUnnamed.name);
        assertEquals("text/html", saveUnnamed.mime);

        assertParseFails(null);
        assertParseFails(new JSONObject().put("id", 0).put("action", "open"));
        assertParseFails(new JSONObject().put("id", 1).put("action", "open").put("extra", true));
        assertParseFails(new JSONObject().put("id", 2).put("action", "delete"));
        assertParseFails(new JSONObject()
                .put("id", 3)
                .put("action", "save")
                .put("format", "pdf")
                .put("text", "nope"));
        assertParseFails(new JSONObject()
                .put("id", 4)
                .put("action", "save")
                .put("format", "roc")
                .put("text", "ok")
                .put("extra", 1));
    }

    @Test
    public void readDecodesUtf8StripsBomAndEnforcesImportLimit() throws Exception {
        byte[] bomPayload = "\ufeff{\"cells\":[]}".getBytes(StandardCharsets.UTF_8);
        assertEquals("{\"cells\":[]}", NotebookDocument.read(new ByteArrayInputStream(bomPayload)));

        byte[] plainPayload = "plain-text".getBytes(StandardCharsets.UTF_8);
        assertEquals("plain-text", NotebookDocument.read(new ByteArrayInputStream(plainPayload)));

        try {
            NotebookDocument.read(null);
            fail("Expected IOException for null stream");
        } catch (IOException expected) {
            // expected
        }

        byte[] oversized = new byte[256 * 1024 + 1];
        try {
            NotebookDocument.read(new ByteArrayInputStream(oversized));
            fail("Expected IOException for oversized import");
        } catch (IOException expected) {
            // expected
        }

        byte[] invalidUtf8 = new byte[]{(byte) 0xFF, (byte) 0xFE};
        try {
            NotebookDocument.read(new ByteArrayInputStream(invalidUtf8));
            fail("Expected IOException for invalid UTF-8");
        } catch (IOException expected) {
            // expected
        }
    }

    private static void assertParseFails(JSONObject payload) {
        try {
            NotebookDocument.parse(payload);
            fail("Expected IOException for invalid payload: " + payload);
        } catch (IOException expected) {
            // expected
        } catch (Exception e) {
            fail("Expected IOException, got: " + e);
        }
    }
}
