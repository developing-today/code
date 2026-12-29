package today.developing.id.launchpad;

import org.junit.Test;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

public final class NotebookDocument0658zTest {

    @Test
    public void protocolAndFormatMimeMappingsRoundTrip() {
        assertEquals("id.notebook.files/v1", NotebookDocument.PROTOCOL);

        assertEquals("application/x-ipynb+json", NotebookDocument.mimeForFormat("ipynb"));
        assertEquals("text/html", NotebookDocument.mimeForFormat("html"));
        assertEquals("text/x-roc", NotebookDocument.mimeForFormat("roc"));
        assertNull(NotebookDocument.mimeForFormat(null));
        assertNull(NotebookDocument.mimeForFormat(""));
        assertNull(NotebookDocument.mimeForFormat("IPYNB"));
        assertNull(NotebookDocument.mimeForFormat("txt"));

        assertTrue(NotebookDocument.isSupportedFormat("ipynb"));
        assertTrue(NotebookDocument.isSupportedFormat("html"));
        assertTrue(NotebookDocument.isSupportedFormat("roc"));
        assertFalse(NotebookDocument.isSupportedFormat("md"));
        assertFalse(NotebookDocument.isSupportedFormat(null));

        assertEquals("ipynb", NotebookDocument.formatForMime("application/x-ipynb+json"));
        assertEquals("html", NotebookDocument.formatForMime("text/html"));
        assertEquals("roc", NotebookDocument.formatForMime("text/x-roc"));
        assertNull(NotebookDocument.formatForMime(null));
        assertNull(NotebookDocument.formatForMime("text/plain"));
        assertNull(NotebookDocument.formatForMime("text/html; charset=utf-8"));
    }

    @Test
    public void importAndExportSizeLimitsCheckExactBoundaries() {
        int importMax = 256 * 1024;
        int exportMax = 1024 * 1024;

        assertTrue(NotebookDocument.withinImportLimit(0));
        assertTrue(NotebookDocument.withinImportLimit(importMax));
        assertFalse(NotebookDocument.withinImportLimit(-1));
        assertFalse(NotebookDocument.withinImportLimit(importMax + 1));

        assertTrue(NotebookDocument.withinExportLimit(0));
        assertTrue(NotebookDocument.withinExportLimit(exportMax));
        assertFalse(NotebookDocument.withinExportLimit(-1));
        assertFalse(NotebookDocument.withinExportLimit(exportMax + 1));
    }

    @Test
    public void sanitizeStemStripsMatchingExtensionAndRejectsUnsafeNames() {
        assertEquals("Lab 1", NotebookDocument.sanitizeStem("Lab 1.IPYNB", "ipynb"));
        assertEquals("Demo_2-final", NotebookDocument.sanitizeStem("Demo_2-final.roc", "roc"));
        assertEquals("Trailing", NotebookDocument.sanitizeStem("Trailing   ", "html"));
        assertEquals("Café_42", NotebookDocument.sanitizeStem("Café_42.html", "html"));

        assertEquals("Notebook", NotebookDocument.sanitizeStem(null, "ipynb"));
        assertEquals("Notebook", NotebookDocument.sanitizeStem("", "ipynb"));
        assertEquals("Notebook", NotebookDocument.sanitizeStem("../escape", "ipynb"));
        assertEquals("Notebook", NotebookDocument.sanitizeStem(" leading-space", "ipynb"));
        assertEquals("Notebook", NotebookDocument.sanitizeStem("nested/path", "roc"));
        assertEquals("Notebook", NotebookDocument.sanitizeStem("wrong.ext", "roc"));

        StringBuilder tooLong = new StringBuilder();
        for (int i = 0; i < 81; i++) tooLong.append('a');
        assertEquals("Notebook", NotebookDocument.sanitizeStem(tooLong.toString(), "roc"));
    }

    @Test
    public void acceptsMatchesOnlyOfflineNotebookPage() {
        assertTrue(NotebookDocument.accepts(OfflineAssets.page("notebook")));
        assertFalse(NotebookDocument.accepts(OfflineAssets.page("other")));
        assertFalse(NotebookDocument.accepts(OfflineAssets.page("notebook", "42")));
        assertFalse(NotebookDocument.accepts(CatalogRouting.playerUrl("notebook", null)));
        assertFalse(NotebookDocument.accepts(null));
    }

    @Test
    public void readDecodesUtf8StripsLeadingBomAndEnforcesImportLimit() throws Exception {
        assertEquals("", NotebookDocument.read(new ByteArrayInputStream(new byte[0])));

        byte[] bomUtf8 = "﻿hello λ﻿".getBytes(StandardCharsets.UTF_8);
        assertEquals("hello λ﻿", NotebookDocument.read(new ByteArrayInputStream(bomUtf8)));

        byte[] exactLimit = new byte[256 * 1024];
        for (int i = 0; i < exactLimit.length; i++) exactLimit[i] = 'x';
        assertEquals(256 * 1024, NotebookDocument.read(new ByteArrayInputStream(exactLimit)).length());

        try {
            NotebookDocument.read(null);
            fail("Expected IOException for null stream");
        } catch (IOException expected) {
            // expected
        }

        byte[] overLimit = new byte[256 * 1024 + 1];
        for (int i = 0; i < overLimit.length; i++) overLimit[i] = 'x';
        try {
            NotebookDocument.read(new ByteArrayInputStream(overLimit));
            fail("Expected IOException for oversized stream");
        } catch (IOException expected) {
            // expected
        }

        byte[] invalidUtf8 = new byte[]{(byte) 0xFF, (byte) 0xFE};
        try {
            NotebookDocument.read(new ByteArrayInputStream(invalidUtf8));
            fail("Expected IOException for malformed UTF-8");
        } catch (IOException expected) {
            // expected
        }
    }
}
