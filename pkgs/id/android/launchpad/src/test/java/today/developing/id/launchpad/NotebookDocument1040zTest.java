package today.developing.id.launchpad;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import org.json.JSONObject;
import org.junit.Test;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;

public final class NotebookDocument1040zTest {

    @Test
    public void formatAndMimeMappingsRoundTripAndRejectUnknowns() {
        assertEquals("id.notebook.files/v1", NotebookDocument.PROTOCOL);
        assertEquals("application/x-ipynb+json", NotebookDocument.mimeForFormat("ipynb"));
        assertEquals("text/html", NotebookDocument.mimeForFormat("html"));
        assertEquals("text/x-roc", NotebookDocument.mimeForFormat("roc"));
        assertNull(NotebookDocument.mimeForFormat("md"));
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
    }

    @Test
    public void sizeLimitsEnforceNonNegativeBounds() {
        assertTrue(NotebookDocument.withinImportLimit(0));
        assertTrue(NotebookDocument.withinImportLimit(256L * 1024L));
        assertFalse(NotebookDocument.withinImportLimit(-1));
        assertFalse(NotebookDocument.withinImportLimit(256L * 1024L + 1));

        assertTrue(NotebookDocument.withinExportLimit(0));
        assertTrue(NotebookDocument.withinExportLimit(1024L * 1024L));
        assertFalse(NotebookDocument.withinExportLimit(-1));
        assertFalse(NotebookDocument.withinExportLimit(1024L * 1024L + 1));
    }

    @Test
    public void sanitizeStemStripsMatchingExtensionAndRejectsUnsafeNames() {
        assertEquals("Lab Notes", NotebookDocument.sanitizeStem("Lab Notes.IPYNB", "ipynb"));
        assertEquals("my-script_1", NotebookDocument.sanitizeStem("my-script_1.roc", "roc"));
        assertEquals("Notebook", NotebookDocument.sanitizeStem("../etc/passwd", "html"));
        assertEquals("Notebook", NotebookDocument.sanitizeStem("", "roc"));
        assertEquals("Notebook", NotebookDocument.sanitizeStem(null, "ipynb"));
        assertEquals("Notebook", NotebookDocument.sanitizeStem(" leading", "html"));
    }

    @Test
    public void acceptsOnlyOfflineNotebookPageAndValidatesRequestIds() throws Exception {
        assertTrue(NotebookDocument.accepts(OfflineAssets.page("notebook")));
        assertFalse(NotebookDocument.accepts(OfflineAssets.page("study")));
        assertFalse(NotebookDocument.accepts(null));

        assertEquals(0, NotebookDocument.requestId(null));
        assertEquals(0, NotebookDocument.requestId(new JSONObject()));
        assertEquals(0, NotebookDocument.requestId(new JSONObject().put("id", 0)));
        assertEquals(0, NotebookDocument.requestId(new JSONObject().put("id", -5)));
        assertEquals(0, NotebookDocument.requestId(new JSONObject().put("id", "7")));
        assertEquals(42, NotebookDocument.requestId(new JSONObject().put("id", 42)));
    }

    @Test
    public void parseHandlesOpenAndSaveRequestsAndRejectsMalformedPayloads() throws Exception {
        JSONObject openJson = new JSONObject()
                .put("id", 7)
                .put("action", "open");
        NotebookDocument openDoc = NotebookDocument.parse(openJson);
        assertEquals(7, openDoc.id);
        assertTrue(openDoc.isOpen());
        assertTrue(openDoc.isOpenRequest());
        assertFalse(openDoc.isSave());
        assertFalse(openDoc.isSaveRequest());
        assertEquals(0, openDoc.byteLength());

        JSONObject saveJson = new JSONObject()
                .put("id", 9)
                .put("action", "save")
                .put("format", "roc")
                .put("name", "scratch.roc")
                .put("text", "app [main] {}");
        NotebookDocument saveDoc = NotebookDocument.parse(saveJson);
        assertEquals(9, saveDoc.id);
        assertEquals("scratch.roc", saveDoc.name);
        assertEquals("text/x-roc", saveDoc.mime);
        assertTrue(saveDoc.isSave());
        assertTrue(saveDoc.isSaveRequest());
        assertFalse(saveDoc.isOpen());
        assertArrayEquals("app [main] {}".getBytes(StandardCharsets.UTF_8), saveDoc.bytes);
        assertEquals(13, saveDoc.byteLength());

        try {
            NotebookDocument.parse(openJson.put("extra", true));
            fail("Expected IOException for extra field on open request");
        } catch (IOException expected) {
            assertTrue(expected.getMessage().contains("Unsupported"));
        }

        try {
            NotebookDocument.parse(new JSONObject()
                    .put("id", 11)
                    .put("action", "save")
                    .put("format", "exe")
                    .put("text", "nope"));
            fail("Expected IOException for unsupported export format");
        } catch (IOException expected) {
            assertTrue(expected.getMessage().contains("Unsupported"));
        }
    }

    @Test
    public void readStripsUtf8BomAndEnforcesImportLimit() throws Exception {
        byte[] withBom = "﻿{\"cells\":[]}".getBytes(StandardCharsets.UTF_8);
        assertEquals("{\"cells\":[]}", NotebookDocument.read(new ByteArrayInputStream(withBom)));

        try {
            NotebookDocument.read(null);
            fail("Expected IOException on null stream");
        } catch (IOException expected) {
            assertTrue(expected.getMessage().contains("Missing"));
        }

        byte[] oversized = new byte[256 * 1024 + 1];
        try {
            NotebookDocument.read(new ByteArrayInputStream(oversized));
            fail("Expected IOException on oversized import");
        } catch (IOException expected) {
            assertTrue(expected.getMessage().contains("256 KiB"));
        }
    }
}
