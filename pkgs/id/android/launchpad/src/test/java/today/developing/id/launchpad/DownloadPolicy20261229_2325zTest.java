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
 * Pure-JDK unit tests for {@link DownloadPolicy} sanitization, byte limits,
 * and bounded {@code data:} URL decoding. Refs #788.
 */
public final class DownloadPolicy20261229_2325zTest {

    @Test
    public void sanitizeFilenameStripsTraversalControlCharsAndWindowsReservedNames() {
        assertEquals("report.pdf", DownloadPolicy.sanitizeFilename("../../etc/report.pdf", "fallback.bin"));
        assertEquals("notes.txt", DownloadPolicy.sanitizeFilename("C:\\Users\\alice\\notes.txt", "fallback.bin"));
        assertEquals("clean name.png", DownloadPolicy.sanitizeFilename("clean\u202E\t  name*.png", "fallback.bin"));
        assertEquals("_CON.txt", DownloadPolicy.sanitizeFilename("CON.txt", "fallback.bin"));
        assertEquals("_com1", DownloadPolicy.sanitizeFilename("com1", "fallback.bin"));
        assertEquals("_nul.log", DownloadPolicy.sanitizeFilename("nul.log", "fallback.bin"));
        assertEquals("fallback.bin", DownloadPolicy.sanitizeFilename("...   ...", "fallback.bin"));
        assertEquals("download", DownloadPolicy.sanitizeFilename(null, "///"));
    }

    @Test
    public void sanitizeFilenameCapsLongNamesWhilePreservingSafeExtension() {
        String longStem = "a".repeat(200);
        String capped = DownloadPolicy.sanitizeFilename(longStem + ".json", "fallback");
        assertTrue(capped.endsWith(".json"));
        assertTrue(capped.codePointCount(0, capped.length()) <= DownloadPolicy.MAX_FILENAME_LENGTH);
        assertTrue(capped.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);

        // Multi-byte UTF-8 stem (4-byte emoji) must respect the 255-byte filesystem cap.
        String emojiStem = "\uD83D\uDE80".repeat(100);
        String cappedUtf8 = DownloadPolicy.sanitizeFilename(emojiStem + ".bin", "fallback");
        assertTrue(cappedUtf8.endsWith(".bin"));
        assertTrue(cappedUtf8.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);
    }

    @Test
    public void sanitizeHeaderAndMimeTypeNormalizeAndEnforceBounds() {
        assertEquals("attachment; filename=test.txt",
                DownloadPolicy.sanitizeHeaderValue("  attachment;\r\n filename=test.txt\u2028 "));
        String oversized = "x".repeat(DownloadPolicy.MAX_HEADER_LENGTH + 50);
        assertEquals(DownloadPolicy.MAX_HEADER_LENGTH,
                DownloadPolicy.sanitizeHeaderValue(oversized).length());
        assertEquals("", DownloadPolicy.sanitizeHeaderValue(null));

        assertEquals("application/pdf", DownloadPolicy.sanitizeMimeType(" Application/PDF ; charset=utf-8 "));
        assertEquals("text/plain", DownloadPolicy.sanitizeMimeType("TEXT/PLAIN"));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType("not a mime"));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType(null));
    }

    @Test
    public void isWithinByteLimitValidatesDeclaredActualAndMaxBounds() {
        assertTrue(DownloadPolicy.isWithinByteLimit(100, 100, 100));
        assertTrue(DownloadPolicy.isWithinByteLimit(-1, 50, 100));
        assertFalse(DownloadPolicy.isWithinByteLimit(101, 50, 100));
        assertFalse(DownloadPolicy.isWithinByteLimit(50, 101, 100));
        assertFalse(DownloadPolicy.isWithinByteLimit(0, -1, 100));
        assertFalse(DownloadPolicy.isWithinByteLimit(0, 0, -1));
    }

    @Test
    public void parseDataUrlDecodesBase64AndPercentEncodedWithinBounds() {
        DownloadPolicy.ParsedDataUrl base64 = DownloadPolicy.parseDataUrl(
                "DATA:application/json;charset=utf-8;base64, eyJvayI6\n dHJ1ZX0=", 64);
        assertNotNull(base64);
        assertEquals("application/json", base64.mime);
        assertArrayEquals("{\"ok\":true}".getBytes(StandardCharsets.UTF_8), base64.bytes);

        DownloadPolicy.ParsedDataUrl pct = DownloadPolicy.parseDataUrl("data:,hello%20world%21", 64);
        assertNotNull(pct);
        assertEquals("text/plain", pct.mime);
        assertArrayEquals("hello world!".getBytes(StandardCharsets.UTF_8), pct.bytes);

        // Over-limit, malformed escape, missing comma, and non-data schemes return null.
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain;base64,aGVsbG8gd29ybGQ=", 4));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain,bad%2Gescape", 64));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain;no-comma", 64));
        assertNull(DownloadPolicy.parseDataUrl("https://example.com/file.bin", 64));
        assertNull(DownloadPolicy.parseDataUrl("data:,ok", 0));
        assertNull(DownloadPolicy.parseDataUrl("data:,ok", DownloadPolicy.MAX_SINGLE_SHOT_BYTES + 1));
    }
}
