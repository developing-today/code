package today.developing.id.launchpad;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import java.nio.charset.StandardCharsets;
import org.junit.Test;

/** Edge-case regression tests for {@link DownloadPolicy}. Refs #20785, #20792. */
public final class DownloadPolicy0828zTest {

    @Test
    public void sanitizeFilenameStripsTraversalReservedNamesAndControlChars() {
        assertEquals("report.pdf", DownloadPolicy.sanitizeFilename("../../secret\\dir/report.pdf", "fallback.bin"));
        assertEquals("_CON.txt", DownloadPolicy.sanitizeFilename("CON.txt", "fallback.bin"));
        assertEquals("_nul", DownloadPolicy.sanitizeFilename("nul", "fallback.bin"));
        assertEquals("_COM1.json", DownloadPolicy.sanitizeFilename("COM1.json", "fallback.bin"));
        assertEquals("clean name.txt", DownloadPolicy.sanitizeFilename("clean\u200B\r\n   name:*.txt", "fallback.bin"));
        assertEquals("fallback.bin", DownloadPolicy.sanitizeFilename("...   ...", "fallback.bin"));
        assertEquals("download", DownloadPolicy.sanitizeFilename("///", "..."));
    }

    @Test
    public void sanitizeFilenameCapsCodePointsAndUtf8BytesWhilePreservingSafeExtension() {
        StringBuilder longAscii = new StringBuilder();
        for (int i = 0; i < 160; i++) {
            longAscii.append('a');
        }
        String cappedAscii = DownloadPolicy.sanitizeFilename(longAscii + ".json", "fallback");
        assertTrue(cappedAscii.endsWith(".json"));
        assertTrue(cappedAscii.codePointCount(0, cappedAscii.length()) <= DownloadPolicy.MAX_FILENAME_LENGTH);
        assertTrue(cappedAscii.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);

        // 4-byte emoji forces UTF-8 byte cap before codepoint cap.
        StringBuilder emojis = new StringBuilder();
        for (int i = 0; i < 80; i++) {
            emojis.append("\uD83D\uDE80");
        }
        String cappedEmoji = DownloadPolicy.sanitizeFilename(emojis + ".png", "fallback");
        assertTrue(cappedEmoji.endsWith(".png"));
        assertTrue(cappedEmoji.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);
    }

    @Test
    public void sanitizeHeaderAndMimeRejectControlInjectionAndInvalidTypes() {
        assertEquals("attachment; filename=a.txt",
                DownloadPolicy.sanitizeHeaderValue("  attachment;\r\n filename=a.txt\u2028 "));
        StringBuilder oversized = new StringBuilder();
        for (int i = 0; i < DownloadPolicy.MAX_HEADER_LENGTH + 50; i++) {
            oversized.append('x');
        }
        assertEquals(DownloadPolicy.MAX_HEADER_LENGTH,
                DownloadPolicy.sanitizeHeaderValue(oversized.toString()).length());
        assertEquals("", DownloadPolicy.sanitizeHeaderValue(null));

        assertEquals("text/plain", DownloadPolicy.sanitizeMimeType(" Text/Plain ; charset=utf-8 "));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType("bad mime/type"));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType(null));
    }

    @Test
    public void httpDownloadRedirectAndByteLimitsEnforceSameOriginAndBounds() {
        String base = Catalog.ORIGIN + "/try/pages/export.download";
        assertTrue(DownloadPolicy.isAllowedHttpDownload(base));
        assertTrue(DownloadPolicy.isDownloadPath(base));
        assertFalse(DownloadPolicy.isAllowedHttpDownload(base + "?approve-link=abc"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload(base + "?native-google=1"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload("https://example.com/file.download"));

        assertEquals(
                Catalog.ORIGIN + "/try/pages/next.download",
                DownloadPolicy.resolveSameOriginRedirect(base, "next.download"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(base, "https://example.com/evil.download"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(base, "next.download?pair=1"));

        assertTrue(DownloadPolicy.isWithinByteLimit(-1L, 100L, 100L));
        assertTrue(DownloadPolicy.isWithinByteLimit(50L, 50L, 100L));
        assertFalse(DownloadPolicy.isWithinByteLimit(101L, 50L, 100L));
        assertFalse(DownloadPolicy.isWithinByteLimit(50L, 101L, 100L));
        assertFalse(DownloadPolicy.isWithinByteLimit(10L, -1L, 100L));
    }

    @Test
    public void parseDataUrlHandlesBase64PercentEncodingAndRejectsOverflowOrMalformed() {
        DownloadPolicy.ParsedDataUrl b64 = DownloadPolicy.parseDataUrl(
                "data:application/json;charset=utf-8;base64, eyJhIjoxfQ== ", 64);
        assertNotNull(b64);
        assertEquals("application/json", b64.mime);
        assertEquals("{\"a\":1}", new String(b64.bytes, StandardCharsets.UTF_8));

        DownloadPolicy.ParsedDataUrl pct = DownloadPolicy.parseDataUrl("data:,hello%20world", 64);
        assertNotNull(pct);
        assertEquals("text/plain", pct.mime);
        assertArrayEquals("hello world".getBytes(StandardCharsets.UTF_8), pct.bytes);

        // Overflow, bad padding, bad percent hex, and zero maxBytes fail closed.
        assertNull(DownloadPolicy.parseDataUrl("data:;base64,eyJhIjoxfQ==", 3));
        assertNull(DownloadPolicy.parseDataUrl("data:;base64,abc", 64));
        assertNull(DownloadPolicy.parseDataUrl("data:,bad%2Ghex", 64));
        assertNull(DownloadPolicy.parseDataUrl("data:,ok", 0));
    }
}
