package today.developing.id.launchpad;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import java.nio.charset.StandardCharsets;
import org.junit.Test;

/** Pure-JVM JUnit 4 security and boundary tests for {@link DownloadPolicy} (Lane B 1436z). */
public final class DownloadPolicy1436zTest {

    @Test
    public void sanitizesTraversalControlCharsAndWindowsReservedFilenames() {
        assertEquals("report.pdf", DownloadPolicy.sanitizeFilename("../../dir/report.pdf", "fallback.bin"));
        assertEquals("_CON.txt", DownloadPolicy.sanitizeFilename("CON.txt", "fallback.bin"));
        assertEquals("_nul", DownloadPolicy.sanitizeFilename("nul", "fallback.bin"));
        assertEquals("_COM1.log", DownloadPolicy.sanitizeFilename("COM1.log", "fallback.bin"));
        assertEquals("clean.png", DownloadPolicy.sanitizeFilename("cle\u202Ean\u200B.png", "fallback.bin"));
        assertEquals("fallback.bin", DownloadPolicy.sanitizeFilename("   ...   ", "fallback.bin"));
        assertEquals("download", DownloadPolicy.sanitizeFilename(null, null));
    }

    @Test
    public void capsLongFilenamesWhilePreservingSafeExtensionAndUtf8Bounds() {
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < 200; i++) {
            sb.append('a');
        }
        sb.append(".json");
        String capped = DownloadPolicy.sanitizeFilename(sb.toString(), "fallback");
        assertTrue(capped.endsWith(".json"));
        assertTrue(capped.codePointCount(0, capped.length()) <= DownloadPolicy.MAX_FILENAME_LENGTH);
        assertTrue(capped.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);

        // Multi-byte UTF-8 characters (4 bytes each) must stay within MAX_FILENAME_BYTES.
        StringBuilder multi = new StringBuilder();
        for (int i = 0; i < 100; i++) {
            multi.append("\uD83D\uDE80");
        }
        multi.append(".txt");
        String cappedMulti = DownloadPolicy.sanitizeFilename(multi.toString(), "fallback");
        assertTrue(cappedMulti.endsWith(".txt"));
        assertTrue(cappedMulti.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);
    }

    @Test
    public void sanitizesHeadersMimeTypesAndByteLimits() {
        assertEquals("attachment; filename=a.txt", DownloadPolicy.sanitizeHeaderValue("attachment;\r\n filename=a.txt\u2028"));
        assertEquals("", DownloadPolicy.sanitizeHeaderValue(null));

        assertEquals("application/json", DownloadPolicy.sanitizeMimeType("Application/JSON; charset=utf-8"));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType("not a mime"));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType(null));

        assertTrue(DownloadPolicy.isWithinByteLimit(-1L, 1024L, 2048L));
        assertTrue(DownloadPolicy.isWithinByteLimit(2048L, 2048L, 2048L));
        assertFalse(DownloadPolicy.isWithinByteLimit(2049L, 100L, 2048L));
        assertFalse(DownloadPolicy.isWithinByteLimit(-1L, 2049L, 2048L));
        assertFalse(DownloadPolicy.isWithinByteLimit(0L, -1L, 2048L));
    }

    @Test
    public void parsesBoundedBase64AndPercentEncodedDataUrlsSafely() {
        DownloadPolicy.ParsedDataUrl b64 = DownloadPolicy.parseDataUrl("data:text/plain;base64,SGVsbG8=", 16);
        assertNotNull(b64);
        assertEquals("text/plain", b64.mime);
        assertArrayEquals("Hello".getBytes(StandardCharsets.UTF_8), b64.bytes);

        DownloadPolicy.ParsedDataUrl pct = DownloadPolicy.parseDataUrl("data:application/json,{%22ok%22:true}", 64);
        assertNotNull(pct);
        assertEquals("application/json", pct.mime);
        assertEquals("{\"ok\":true}", new String(pct.bytes, StandardCharsets.UTF_8));

        // Exceeding maxBytes, malformed percent hex, missing comma, or control chars in header return null.
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain;base64,SGVsbG8=", 4));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain,bad%ZZhex", 32));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain", 32));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain\r\n;base64,SGVsbG8=", 32));
        assertNull(DownloadPolicy.parseDataUrl("https://example.com/file.txt", 32));
    }
}
