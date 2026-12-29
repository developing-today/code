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
 * Pure-JVM unit tests for {@link DownloadPolicy} validation, sanitization,
 * same-origin redirect handling, and bounded data URL decoding.
 */
public final class DownloadPolicy1545zTest {

    private static String repeatChar(char c, int count) {
        StringBuilder sb = new StringBuilder(count);
        for (int i = 0; i < count; i++) {
            sb.append(c);
        }
        return sb.toString();
    }

    @Test
    public void sanitizeFilenameStripsTraversalUnsafeCharsAndReservedStems() {
        assertEquals("report.pdf", DownloadPolicy.sanitizeFilename("../../dir\\sub/report.pdf", "fallback.bin"));
        assertEquals("hello world.txt", DownloadPolicy.sanitizeFilename("  hello:*?\"<>|   world.txt  ", "fallback.bin"));
        assertEquals("_CON.txt", DownloadPolicy.sanitizeFilename("CON.txt", "fallback.bin"));
        assertEquals("_nul", DownloadPolicy.sanitizeFilename("nul", "fallback.bin"));
        assertEquals("_LPT9.log", DownloadPolicy.sanitizeFilename("LPT9.log", "fallback.bin"));
        assertEquals("fallback.bin", DownloadPolicy.sanitizeFilename("...   ...", "fallback.bin"));
        assertEquals("download", DownloadPolicy.sanitizeFilename(null, "///"));
    }

    @Test
    public void sanitizeFilenameCapsLengthAndUtf8BytesPreservingExtension() {
        String longAscii = repeatChar('a', 200) + ".json";
        String cappedAscii = DownloadPolicy.sanitizeFilename(longAscii, "fallback.bin");
        assertTrue(cappedAscii.endsWith(".json"));
        assertTrue(cappedAscii.codePointCount(0, cappedAscii.length()) <= DownloadPolicy.MAX_FILENAME_LENGTH);
        assertTrue(cappedAscii.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);

        // 4-byte UTF-8 emoji sequence: 70 code points = 280 bytes (> 255 byte limit)
        StringBuilder emojiStem = new StringBuilder();
        for (int i = 0; i < 70; i++) {
            emojiStem.append("\uD83D\uDE80");
        }
        String cappedEmoji = DownloadPolicy.sanitizeFilename(emojiStem.toString() + ".png", "fallback.bin");
        assertTrue(cappedEmoji.endsWith(".png"));
        assertTrue(cappedEmoji.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);
    }

    @Test
    public void sanitizeHeaderAndMimeEnforceBoundsAndFallback() {
        assertEquals("", DownloadPolicy.sanitizeHeaderValue(null));
        assertEquals("attachment; filename=test", DownloadPolicy.sanitizeHeaderValue("attachment;\r\n filename=test\u2028"));
        String overlong = repeatChar('x', DownloadPolicy.MAX_HEADER_LENGTH + 50);
        assertEquals(DownloadPolicy.MAX_HEADER_LENGTH, DownloadPolicy.sanitizeHeaderValue(overlong).length());

        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType(null));
        assertEquals("application/json", DownloadPolicy.sanitizeMimeType("  Application/JSON ; charset=utf-8 "));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType("text/plain\r\nX-Injected: 1"));
    }

    @Test
    public void sameOriginDownloadsRedirectsAndDownloadPathsEnforceOrigin() {
        String base = CatalogRouting.ORIGIN + "/files/demo.download";
        assertTrue(DownloadPolicy.isAllowedHttpDownload(base));
        assertTrue(DownloadPolicy.isDownloadPath(base));
        assertFalse(DownloadPolicy.isDownloadPath(CatalogRouting.ORIGIN + "/files/demo.txt"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload("https://evil.example.com/files/demo.download"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload(CatalogRouting.ORIGIN + "/files/bad\\path.download"));

        assertEquals(
                CatalogRouting.ORIGIN + "/files/next.download",
                DownloadPolicy.resolveSameOriginRedirect(base, "/files/next.download")
        );
        assertNull(DownloadPolicy.resolveSameOriginRedirect(base, "https://evil.example.com/next.download"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(base, "   "));
    }

    @Test
    public void byteLimitsAndDataUrlParsingRespectBounds() {
        assertTrue(DownloadPolicy.isWithinByteLimit(-1, 1024, 2048));
        assertTrue(DownloadPolicy.isWithinByteLimit(1024, 1024, 2048));
        assertFalse(DownloadPolicy.isWithinByteLimit(4096, 1024, 2048));
        assertFalse(DownloadPolicy.isWithinByteLimit(1024, 2049, 2048));
        assertFalse(DownloadPolicy.isWithinByteLimit(0, -1, 2048));

        DownloadPolicy.ParsedDataUrl b64 = DownloadPolicy.parseDataUrl(
                "data:application/json;base64,eyJvayI6dHJ1ZX0=",
                64
        );
        assertNotNull(b64);
        assertEquals("application/json", b64.mime);
        assertArrayEquals("{\"ok\":true}".getBytes(StandardCharsets.UTF_8), b64.bytes);

        // Over maxBytes cap must return null
        assertNull(DownloadPolicy.parseDataUrl("data:application/json;base64,eyJvayI6dHJ1ZX0=", 4));

        DownloadPolicy.ParsedDataUrl pct = DownloadPolicy.parseDataUrl("data:text/plain,hello%20world", 32);
        assertNotNull(pct);
        assertEquals("text/plain", pct.mime);
        assertArrayEquals("hello world".getBytes(StandardCharsets.UTF_8), pct.bytes);

        assertNull(DownloadPolicy.parseDataUrl("https://example.com/not-data", 32));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain;base64,not_valid_b64!", 32));
    }
}
