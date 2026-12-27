package today.developing.id.launchpad;

import org.json.JSONObject;
import org.junit.Test;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;

import static org.junit.Assert.*;

/**
 * Unit tests for {@link NotebookDocument} format/MIME mapping, stem sanitization,
 * wire request parsing, and UTF-8 BOM/limit handling.
 */
public final class NotebookDocument2143zTest {
    @Test
    public void formatMimeMappingAndLimitsAreSymmetricAndBounded() {
        assertEquals("application/x-ipynb+json", NotebookDocument.mimeForFormat("ipynb"));
        assertEquals("text/html", NotebookDocument.mimeForFormat("html"));
        assertEquals("text/x-roc", NotebookDocument.mimeForFormat("roc"));
        assertNull(NotebookDocument.mimeForFormat("exe"));
        assertNull(NotebookDocument.mimeForFormat(null));

        assertTrue(NotebookDocument.isSupportedFormat("roc"));
        assertFalse(NotebookDocument.isSupportedFormat("sh"));

        assertEquals("ipynb", NotebookDocument.formatForMime("application/x-ipynb+json"));
        assertEquals("html", NotebookDocument.formatForMime("text/html"));
        assertEquals("roc", NotebookDocument.formatForMime("text/x-roc"));
        assertNull(NotebookDocument.formatForMime("application/octet-stream"));
        assertNull(NotebookDocument.formatForMime(null));

        assertTrue(NotebookDocument.withinImportLimit(0));
        assertTrue(NotebookDocument.withinImportLimit(256 * 1024));
        assertFalse(NotebookDocument.withinImportLimit(-1));
        assertFalse(NotebookDocument.withinImportLimit(256 * 1024 + 1));

        assertTrue(NotebookDocument.withinExportLimit(1024 * 1024));
        assertFalse(NotebookDocument.withinExportLimit(1024 * 1024 + 1));
    }

    @Test
    public void sanitizeStemStripsMatchingExtensionAndRejectsUnsafePaths() {
        assertEquals("My Notes", NotebookDocument.sanitizeStem("My Notes.roc", "roc"));
        assertEquals("report_2026", NotebookDocument.sanitizeStem("report_2026.IPYNB", "ipynb"));
        assertEquals("Notebook", NotebookDocument.sanitizeStem("../etc/passwd", "roc"));
        assertEquals("Notebook", NotebookDocument.sanitizeStem("bad/name", "html"));
        assertEquals("Notebook", NotebookDocument.sanitizeStem("", "roc"));
        assertEquals("Notebook", NotebookDocument.sanitizeStem(null, "roc"));
    }

    @Test
    public void parseOpenAndSaveRequestsValidateStrictWireShape() throws Exception {
        assertEquals(0, NotebookDocument.requestId(null));
        assertEquals(0, NotebookDocument.requestId(new JSONObject("{\"id\":0}")));
        assertEquals(0, NotebookDocument.requestId(new JSONObject("{\"id\":\"7\"}")));
        assertEquals(7, NotebookDocument.requestId(new JSONObject("{\"id\":7}")));

        NotebookDocument openDoc = NotebookDocument.parse(new JSONObject("{\"id\":3,\"action\":\"open\"}"));
        assertEquals(3, openDoc.id);
        assertTrue(openDoc.isOpen());
        assertTrue(openDoc.isOpenRequest());
        assertFalse(openDoc.isSave());
        assertFalse(openDoc.isSaveRequest());
        assertEquals(0, openDoc.byteLength());

        NotebookDocument saveDoc = NotebookDocument.parse(new JSONObject(
                "{\"id\":4,\"action\":\"save\",\"format\":\"roc\",\"name\":\"demo.roc\",\"text\":\"app []\"}"));
        assertEquals(4, saveDoc.id);
        assertTrue(saveDoc.isSave());
        assertTrue(saveDoc.isSaveRequest());
        assertEquals("demo.roc", saveDoc.name);
        assertEquals("text/x-roc", saveDoc.mime);
        assertEquals(6, saveDoc.byteLength());

        // Extra unexpected field on open request must fail.
        try {
            NotebookDocument.parse(new JSONObject("{\"id\":5,\"action\":\"open\",\"extra\":true}"));
            fail("Expected IOException for extra field");
        } catch (IOException expected) {
            // expected
        }

        // Unsupported export format must fail.
        try {
            NotebookDocument.parse(new JSONObject(
                    "{\"id\":6,\"action\":\"save\",\"format\":\"exe\",\"text\":\"hi\"}"));
            fail("Expected IOException for unsupported format");
        } catch (IOException expected) {
            // expected
        }
    }

    @Test
    public void readStripsUtf8BomAndEnforcesImportLimit() throws Exception {
        byte[] bomContent = "\ufeff{\"cells\":[]}".getBytes(StandardCharsets.UTF_8);
        assertEquals("{\"cells\":[]}", NotebookDocument.read(new ByteArrayInputStream(bomContent)));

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
    }
}
