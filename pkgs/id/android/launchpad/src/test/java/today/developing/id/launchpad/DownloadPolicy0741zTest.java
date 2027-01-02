package today.developing.id.launchpad;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import java.nio.charset.StandardCharsets;
import org.junit.Test;

public final class DownloadPolicy0741zTest {

    @Test
    public void sanitizeFilenameStripsTraversalControlsReservedNamesAndCapsLength() {
        assertEquals("passwd", DownloadPolicy.sanitizeFilename("../../etc/passwd", "fallback.bin"));
        assertEquals("report.pdf", DownloadPolicy.sanitizeFilename("C:\\tmp\\dir\\report.pdf", "fallback.bin"));
        assertEquals("safe.txt", DownloadPolicy.sanitizeFilename("sa\u202Efe\u0000.txt", "fallback.bin"));
        assertEquals("_CON.txt", DownloadPolicy.sanitizeFilename("CON.txt", "fallback.bin"));
        assertEquals("_nul", DownloadPolicy.sanitizeFilename("nul", "fallback.bin"));
        assertEquals("fallback.bin", DownloadPolicy.sanitizeFilename("... ...", "fallback.bin"));
        assertEquals("download", DownloadPolicy.sanitizeFilename(" ", "..."));

        StringBuilder longStem = new StringBuilder();
        for (int i = 0; i < 180; i++) {
            longStem.append('a');
        }
        String capped = DownloadPolicy.sanitizeFilename(longStem + ".wasm", "fallback");
        assertTrue(capped.endsWith(".wasm"));
        assertTrue(capped.codePointCount(0, capped.length()) <= DownloadPolicy.MAX_FILENAME_LENGTH);
        assertTrue(capped.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);
    }

    @Test
    public void sanitizeHeaderAndMimeEnforceBoundsAndSafeGrammar() {
        assertEquals("inline; filename=test.txt",
                DownloadPolicy.sanitizeHeaderValue(" inline;\r\n filename=test.txt\u2028 "));
        assertEquals("", DownloadPolicy.sanitizeHeaderValue(null));

        StringBuilder huge = new StringBuilder();
        for (int i = 0; i < DownloadPolicy.MAX_HEADER_LENGTH + 50; i++) {
            huge.append('x');
        }
        assertEquals(DownloadPolicy.MAX_HEADER_LENGTH,
                DownloadPolicy.sanitizeHeaderValue(huge.toString()).length());

        assertEquals("application/wasm",
                DownloadPolicy.sanitizeMimeType(" Application/WASM ; charset=utf-8 "));
        assertEquals("application/octet-stream",
                DownloadPolicy.sanitizeMimeType("text/html\r\nX-Injected: 1"));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType(null));
    }

    @Test
    public void isWithinByteLimitEnforcesDeclaredActualAndMaxBounds() {
        assertTrue(DownloadPolicy.isWithinByteLimit(-1L, 1024L, 4096L));
        assertTrue(DownloadPolicy.isWithinByteLimit(4096L, 4096L, 4096L));
        assertFalse(DownloadPolicy.isWithinByteLimit(4097L, 100L, 4096L));
        assertFalse(DownloadPolicy.isWithinByteLimit(-1L, 4097L, 4096L));
        assertFalse(DownloadPolicy.isWithinByteLimit(0L, -1L, 4096L));
        assertFalse(DownloadPolicy.isWithinByteLimit(0L, 0L, -1L));
    }

    @Test
    public void parseDataUrlHandlesBoundedBase64PercentEncodingAndRejectsOversized() {
        DownloadPolicy.ParsedDataUrl b64 =
                DownloadPolicy.parseDataUrl("data:application/json;base64, eyJvayI6dHJ1ZX0= ", 64);
        assertNotNull(b64);
        assertEquals("application/json", b64.mime);
        assertArrayEquals("{\"ok\":true}".getBytes(StandardCharsets.UTF_8), b64.bytes);

        DownloadPolicy.ParsedDataUrl pct =
                DownloadPolicy.parseDataUrl("data:,hello%20world%21", 64);
        assertNotNull(pct);
        assertEquals("text/plain", pct.mime);
        assertArrayEquals("hello world!".getBytes(StandardCharsets.UTF_8), pct.bytes);

        // Exceeding maxBytes or malformed syntax returns null.
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain;base64,aGVsbG8=", 4));
        assertNull(DownloadPolicy.parseDataUrl("data:,hello", 4));
        assertNull(DownloadPolicy.parseDataUrl("data:,bad%2", 32));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain;base64,not*valid", 32));
        assertNull(DownloadPolicy.parseDataUrl("https://example.com/file.bin", 32));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain;base64,YQ==", 0));
    }
}
