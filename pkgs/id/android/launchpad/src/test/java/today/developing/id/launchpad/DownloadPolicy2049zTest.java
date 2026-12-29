package today.developing.id.launchpad;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import java.nio.charset.StandardCharsets;
import java.util.Base64;
import org.junit.Test;

public final class DownloadPolicy2049zTest {

    @Test
    public void sanitizeFilenameStripsTraversalUnsafeCharsAndPrefixesWindowsReserved() {
        assertEquals("passwd", DownloadPolicy.sanitizeFilename("../../etc/passwd", "fallback.bin"));
        assertEquals("note.txt", DownloadPolicy.sanitizeFilename("C:\\Users\\demo\\note.txt", "fallback.bin"));
        assertEquals("abcdefgh.png", DownloadPolicy.sanitizeFilename("a:b*c?d\"e<f>g|h.png", "fallback.bin"));
        assertEquals("_CON.txt", DownloadPolicy.sanitizeFilename("CON.txt", "fallback.bin"));
        assertEquals("_aux", DownloadPolicy.sanitizeFilename("aux", "fallback.bin"));
        assertEquals("_LPT1.pdf", DownloadPolicy.sanitizeFilename("LPT1.pdf", "fallback.bin"));
        assertEquals("report.pdf", DownloadPolicy.sanitizeFilename("...", "report.pdf"));
        assertEquals("download", DownloadPolicy.sanitizeFilename(null, null));
    }

    @Test
    public void sanitizeFilenamePreservesSafeExtensionWhenCappingLengthAndUtf8Bytes() {
        StringBuilder longStem = new StringBuilder();
        for (int i = 0; i < 200; i++) {
            longStem.append('a');
        }
        String capped = DownloadPolicy.sanitizeFilename(longStem + ".wasm", "fallback.bin");
        assertTrue(capped.endsWith(".wasm"));
        assertTrue(capped.codePointCount(0, capped.length()) <= DownloadPolicy.MAX_FILENAME_LENGTH);
        assertTrue(capped.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);

        StringBuilder multibyte = new StringBuilder();
        for (int i = 0; i < 100; i++) {
            multibyte.append("\u65E5");
        }
        String cappedUtf8 = DownloadPolicy.sanitizeFilename(multibyte + ".json", "fallback.bin");
        assertTrue(cappedUtf8.endsWith(".json"));
        assertTrue(cappedUtf8.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);
    }

    @Test
    public void sanitizeHeaderValueAndMimeTypeEnforceBoundsAndFallback() {
        assertEquals("", DownloadPolicy.sanitizeHeaderValue(null));
        assertEquals("inline; filename=ok", DownloadPolicy.sanitizeHeaderValue("  inline;\r\n filename=ok\u0007  "));
        StringBuilder longHeader = new StringBuilder();
        for (int i = 0; i < DownloadPolicy.MAX_HEADER_LENGTH + 50; i++) {
            longHeader.append('x');
        }
        assertEquals(DownloadPolicy.MAX_HEADER_LENGTH, DownloadPolicy.sanitizeHeaderValue(longHeader.toString()).length());

        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType(null));
        assertEquals("text/plain", DownloadPolicy.sanitizeMimeType("  TEXT/PLAIN ; charset=utf-8 "));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType("bad mime/type"));
    }

    @Test
    public void isWithinByteLimitEnforcesDeclaredAndActualBounds() {
        assertTrue(DownloadPolicy.isWithinByteLimit(-1, 1024, 1024));
        assertTrue(DownloadPolicy.isWithinByteLimit(1024, 512, 1024));
        assertFalse(DownloadPolicy.isWithinByteLimit(1025, 512, 1024));
        assertFalse(DownloadPolicy.isWithinByteLimit(-1, 1025, 1024));
        assertFalse(DownloadPolicy.isWithinByteLimit(0, -1, 1024));
        assertFalse(DownloadPolicy.isWithinByteLimit(0, 0, -1));
    }

    @Test
    public void parseDataUrlHandlesBoundedBase64PercentEncodingAndRejectsOverflow() {
        byte[] hello = "hello world".getBytes(StandardCharsets.UTF_8);
        String b64 = Base64.getEncoder().encodeToString(hello);
        DownloadPolicy.ParsedDataUrl parsedB64 = DownloadPolicy.parseDataUrl(
                "data:application/json;charset=utf-8;base64," + b64.substring(0, 4) + " \n" + b64.substring(4),
                64);
        assertNotNull(parsedB64);
        assertEquals("application/json", parsedB64.mime);
        assertArrayEquals(hello, parsedB64.bytes);

        DownloadPolicy.ParsedDataUrl parsedPct = DownloadPolicy.parseDataUrl("data:,hi%20roc%21", 64);
        assertNotNull(parsedPct);
        assertEquals("text/plain", parsedPct.mime);
        assertEquals("hi roc!", new String(parsedPct.bytes, StandardCharsets.UTF_8));

        assertNull(DownloadPolicy.parseDataUrl("data:text/plain;base64," + b64, hello.length - 1));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain;base64,abc", 64));
        assertNull(DownloadPolicy.parseDataUrl("data:,bad%2", 64));
        assertNull(DownloadPolicy.parseDataUrl("data:,bad%ZZ", 64));
        assertNull(DownloadPolicy.parseDataUrl("https://example.com/file.bin", 64));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain,ok", 0));
    }
}
