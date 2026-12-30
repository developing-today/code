package today.developing.id.launchpad;

import org.junit.Test;

import java.nio.charset.StandardCharsets;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/**
 * JVM unit tests for {@link DownloadPolicy} filename, header, MIME, byte-limit,
 * and bounded data-URL validation rules (Refs #11820).
 */
public final class DownloadPolicy20261230_0728zTest {

    @Test
    public void sanitizeFilenameStripsTraversalUnsafeCharsAndPrefixesWindowsReserved() {
        assertEquals("report.pdf", DownloadPolicy.sanitizeFilename("../../dir/report.pdf", "fallback.bin"));
        assertEquals("report.pdf", DownloadPolicy.sanitizeFilename("C:\\temp\\report.pdf", "fallback.bin"));
        assertEquals("clean name.txt", DownloadPolicy.sanitizeFilename("  clean:*?\"<>|  name.txt  ", "fallback.bin"));
        assertEquals("_CON.txt", DownloadPolicy.sanitizeFilename("CON.txt", "fallback.bin"));
        assertEquals("_nul", DownloadPolicy.sanitizeFilename("nul", "fallback.bin"));
        assertEquals("fallback.bin", DownloadPolicy.sanitizeFilename("...", "fallback.bin"));
        assertEquals("download", DownloadPolicy.sanitizeFilename("", "..."));
    }

    @Test
    public void sanitizeFilenamePreservesSafeExtensionWhenCappingLongNames() {
        StringBuilder longBase = new StringBuilder();
        for (int i = 0; i < 160; i++) {
            longBase.append('a');
        }
        String sanitized = DownloadPolicy.sanitizeFilename(longBase + ".wasm", "fallback");
        assertTrue(sanitized.endsWith(".wasm"));
        assertTrue(sanitized.codePointCount(0, sanitized.length()) <= DownloadPolicy.MAX_FILENAME_LENGTH);
        assertTrue(sanitized.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);
    }

    @Test
    public void sanitizeHeaderValueAndMimeTypeEnforceBoundsAndSafeDefaults() {
        assertEquals("", DownloadPolicy.sanitizeHeaderValue(null));
        assertEquals("hello world", DownloadPolicy.sanitizeHeaderValue("  hello\r\n world\u2028 "));

        StringBuilder huge = new StringBuilder();
        for (int i = 0; i < DownloadPolicy.MAX_HEADER_LENGTH + 50; i++) {
            huge.append('x');
        }
        assertEquals(DownloadPolicy.MAX_HEADER_LENGTH, DownloadPolicy.sanitizeHeaderValue(huge.toString()).length());

        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType(null));
        assertEquals("text/plain", DownloadPolicy.sanitizeMimeType(" Text/Plain ; charset=utf-8 "));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType("not a valid mime"));
    }

    @Test
    public void isWithinByteLimitEnforcesDeclaredAndActualBounds() {
        assertTrue(DownloadPolicy.isWithinByteLimit(-1, 512, 1024));
        assertTrue(DownloadPolicy.isWithinByteLimit(1024, 1024, 1024));
        assertFalse(DownloadPolicy.isWithinByteLimit(2048, 512, 1024));
        assertFalse(DownloadPolicy.isWithinByteLimit(512, 1025, 1024));
        assertFalse(DownloadPolicy.isWithinByteLimit(0, -1, 1024));
        assertFalse(DownloadPolicy.isWithinByteLimit(0, 0, -1));
    }

    @Test
    public void parseDataUrlDecodesBase64AndPercentEncodedWithinBounds() {
        DownloadPolicy.ParsedDataUrl b64 = DownloadPolicy.parseDataUrl(
                "data:application/json;base64,eyJvayI6dHJ1ZX0=", 64);
        assertNotNull(b64);
        assertEquals("application/json", b64.mime);
        assertArrayEquals("{\"ok\":true}".getBytes(StandardCharsets.UTF_8), b64.bytes);

        DownloadPolicy.ParsedDataUrl pct = DownloadPolicy.parseDataUrl(
                "data:text/plain,hello%20roc%21", 64);
        assertNotNull(pct);
        assertEquals("text/plain", pct.mime);
        assertArrayEquals("hello roc!".getBytes(StandardCharsets.UTF_8), pct.bytes);

        // Exceeding maxBytes or malformed inputs fail closed with null.
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain,toolongpayload", 4));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain;base64,abc", 64));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain,bad%2", 64));
        assertNull(DownloadPolicy.parseDataUrl("https://example.com/file.bin", 64));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain,ok", 0));
    }
}
