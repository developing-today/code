package today.developing.id.launchpad;

import java.nio.charset.StandardCharsets;
import org.junit.Test;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/**
 * Pure-JVM unit tests for {@link DownloadPolicy} filename/header/MIME sanitization,
 * byte-limit checks, and bounded data URL decoding.
 *
 * <p>Refs #1831, #20785.
 */
public final class DownloadPolicy2134zTest {

    private static String repeatChar(char c, int count) {
        StringBuilder sb = new StringBuilder(count);
        for (int i = 0; i < count; i++) {
            sb.append(c);
        }
        return sb.toString();
    }

    @Test
    public void sanitizeFilenameStripsPathsUnsafeCharsAndPrefixesWindowsReserved() {
        assertEquals("passwd", DownloadPolicy.sanitizeFilename("../../etc/passwd", "fallback.txt"));
        assertEquals("notes.txt", DownloadPolicy.sanitizeFilename("C:\\temp\\dir\\notes.txt", "fallback.txt"));
        assertEquals("a.b.cdef.png", DownloadPolicy.sanitizeFilename("a..b..c:d*e?f.png", "fallback.txt"));
        assertEquals("_CON.txt", DownloadPolicy.sanitizeFilename("CON.txt", "fallback.txt"));
        assertEquals("_lpt9", DownloadPolicy.sanitizeFilename("lpt9", "fallback.txt"));
        assertEquals("report.pdf", DownloadPolicy.sanitizeFilename("   ...   ", "report.pdf"));
        assertEquals("download", DownloadPolicy.sanitizeFilename(null, "///...///"));
    }

    @Test
    public void sanitizeFilenameCapsLengthAndUtf8BytesWhilePreservingSafeExtension() {
        String longAscii = repeatChar('a', 200) + ".json";
        String cappedAscii = DownloadPolicy.sanitizeFilename(longAscii, "fallback");
        assertTrue(cappedAscii.endsWith(".json"));
        assertTrue(cappedAscii.codePointCount(0, cappedAscii.length()) <= DownloadPolicy.MAX_FILENAME_LENGTH);
        assertTrue(cappedAscii.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);

        // 4-byte UTF-8 emoji triggers byte cap before code-point cap.
        StringBuilder emojiStem = new StringBuilder();
        for (int i = 0; i < 80; i++) {
            emojiStem.append("\uD83D\uDE80");
        }
        String cappedUtf8 = DownloadPolicy.sanitizeFilename(emojiStem.toString() + ".bin", "fallback");
        assertTrue(cappedUtf8.endsWith(".bin"));
        assertTrue(cappedUtf8.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);
        assertTrue(cappedUtf8.codePointCount(0, cappedUtf8.length()) <= DownloadPolicy.MAX_FILENAME_LENGTH);
    }

    @Test
    public void sanitizeHeaderValueAndMimeTypeEnforceBoundsAndSafeDefaults() {
        assertEquals("inline; filename=test.txt",
                DownloadPolicy.sanitizeHeaderValue("  inline; \r\nfilename=test.txt\u2028 "));
        String overHeader = repeatChar('h', DownloadPolicy.MAX_HEADER_LENGTH + 50);
        assertEquals(DownloadPolicy.MAX_HEADER_LENGTH,
                DownloadPolicy.sanitizeHeaderValue(overHeader).length());
        assertEquals("", DownloadPolicy.sanitizeHeaderValue(null));

        assertEquals("text/plain", DownloadPolicy.sanitizeMimeType("  TEXT/PLAIN ; charset=utf-8 "));
        assertEquals("application/vnd.id+json",
                DownloadPolicy.sanitizeMimeType("Application/Vnd.Id+Json"));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType("not a mime"));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType(null));
    }

    @Test
    public void isWithinByteLimitValidatesDeclaredAndActualBounds() {
        assertTrue(DownloadPolicy.isWithinByteLimit(-1L, 0L, 1024L));
        assertTrue(DownloadPolicy.isWithinByteLimit(512L, 512L, 1024L));
        assertFalse(DownloadPolicy.isWithinByteLimit(2048L, 100L, 1024L));
        assertFalse(DownloadPolicy.isWithinByteLimit(512L, 1025L, 1024L));
        assertFalse(DownloadPolicy.isWithinByteLimit(0L, -1L, 1024L));
        assertFalse(DownloadPolicy.isWithinByteLimit(0L, 0L, -1L));
    }

    @Test
    public void parseDataUrlDecodesBase64AndPercentEncodedWithinBounds() {
        DownloadPolicy.ParsedDataUrl b64 = DownloadPolicy.parseDataUrl(
                "data:text/plain;charset=utf-8;base64,SGVs bG8g\nV29ybGQ=", 64);
        assertNotNull(b64);
        assertEquals("text/plain", b64.mime);
        assertArrayEquals("Hello World".getBytes(StandardCharsets.UTF_8), b64.bytes);

        DownloadPolicy.ParsedDataUrl pct = DownloadPolicy.parseDataUrl("data:,hello%20world%21", 64);
        assertNotNull(pct);
        assertEquals("text/plain", pct.mime);
        assertArrayEquals("hello world!".getBytes(StandardCharsets.UTF_8), pct.bytes);

        DownloadPolicy.ParsedDataUrl emptyB64 = DownloadPolicy.parseDataUrl("data:application/octet-stream;base64,  ", 16);
        assertNotNull(emptyB64);
        assertEquals("application/octet-stream", emptyB64.mime);
        assertEquals(0, emptyB64.bytes.length);
    }

    @Test
    public void parseDataUrlRejectsMalformedOversizedAndInvalidInputs() {
        assertNull(DownloadPolicy.parseDataUrl(null, 64));
        assertNull(DownloadPolicy.parseDataUrl("https://example.com/a", 64));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain", 64));
        assertNull(DownloadPolicy.parseDataUrl("data:;base64,abc", 64));
        assertNull(DownloadPolicy.parseDataUrl("data:,bad%2", 64));
        assertNull(DownloadPolicy.parseDataUrl("data:,bad%ZZ", 64));
        assertNull(DownloadPolicy.parseDataUrl("data:,12345", 4));
        assertNull(DownloadPolicy.parseDataUrl("data:,ok", 0));
        assertNull(DownloadPolicy.parseDataUrl("data:,ok", DownloadPolicy.MAX_SINGLE_SHOT_BYTES + 1));
    }
}
