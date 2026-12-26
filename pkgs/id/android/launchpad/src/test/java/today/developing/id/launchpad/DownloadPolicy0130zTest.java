package today.developing.id.launchpad;

import org.junit.Test;

import java.nio.charset.StandardCharsets;
import java.util.Base64;

import static org.junit.Assert.*;

public final class DownloadPolicy0130zTest {
    @Test
    public void sanitizeFilenameStripsTraversalBidiAndPrefixesWindowsReserved() {
        assertEquals("report.pdf", DownloadPolicy.sanitizeFilename("../../dir/report.pdf", "fallback.bin"));
        assertEquals("report.pdf", DownloadPolicy.sanitizeFilename("C:\\temp\\report.pdf", "fallback.bin"));
        assertEquals("_CON.txt", DownloadPolicy.sanitizeFilename("CON.txt", "fallback.bin"));
        assertEquals("_lpt9.log", DownloadPolicy.sanitizeFilename("lpt9.log", "fallback.bin"));
        assertEquals("clean.txt", DownloadPolicy.sanitizeFilename("cl\u202Eean\u200B.txt", "fallback.bin"));
        assertEquals("fallback.bin", DownloadPolicy.sanitizeFilename("...   ...", "fallback.bin"));
        assertEquals("download", DownloadPolicy.sanitizeFilename(null, "///"));
    }

    @Test
    public void sanitizeFilenameCapsLengthAndUtf8BytesWhilePreservingExtension() {
        StringBuilder longAscii = new StringBuilder();
        for (int i = 0; i < 200; i++) {
            longAscii.append('a');
        }
        String capped = DownloadPolicy.sanitizeFilename(longAscii + ".json", "fallback");
        assertTrue(capped.endsWith(".json"));
        assertTrue(capped.codePointCount(0, capped.length()) <= DownloadPolicy.MAX_FILENAME_LENGTH);
        assertTrue(capped.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);

        StringBuilder emojiName = new StringBuilder();
        for (int i = 0; i < 90; i++) {
            emojiName.append("\uD83D\uDE80");
        }
        String cappedUtf8 = DownloadPolicy.sanitizeFilename(emojiName + ".bin", "fallback");
        assertTrue(cappedUtf8.endsWith(".bin"));
        assertTrue(cappedUtf8.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);
    }

    @Test
    public void sanitizeHeaderAndMimeTypeEnforceBoundsAndFallback() {
        assertEquals("attachment; filename=test.txt",
                DownloadPolicy.sanitizeHeaderValue("  attachment;\r\n filename=test.txt\u2028  "));
        StringBuilder huge = new StringBuilder();
        for (int i = 0; i < DownloadPolicy.MAX_HEADER_LENGTH + 50; i++) {
            huge.append('x');
        }
        assertEquals(DownloadPolicy.MAX_HEADER_LENGTH, DownloadPolicy.sanitizeHeaderValue(huge.toString()).length());

        assertEquals("text/plain", DownloadPolicy.sanitizeMimeType(" Text/Plain ; charset=utf-8 "));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType("bad mime/type"));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType(null));
    }

    @Test
    public void sameOriginHttpAndRedirectRulesRejectCrossOriginAndAuthParams() {
        String okUrl = CatalogRouting.ORIGIN + "/try/export/file.download";
        assertTrue(DownloadPolicy.isAllowedHttpDownload(okUrl));
        assertTrue(DownloadPolicy.isDownloadPath(okUrl));
        assertEquals(
                CatalogRouting.ORIGIN + "/try/export/next.bin",
                DownloadPolicy.resolveSameOriginRedirect(okUrl, "next.bin"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(okUrl, "https://evil.example/steal.bin"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(okUrl, "/try/file\r\n.bin"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload("https://evil.example/file.download"));
        assertFalse(DownloadPolicy.isWithinByteLimit(100, 101, 100));
        assertFalse(DownloadPolicy.isWithinByteLimit(101, 10, 100));
        assertTrue(DownloadPolicy.isWithinByteLimit(-1, 64, 100));
    }

    @Test
    public void parseDataUrlHandlesBase64PercentEncodingAndRejectsOversizedOrMalformed() {
        String encoded = Base64.getEncoder().encodeToString("hello world".getBytes(StandardCharsets.UTF_8));
        DownloadPolicy.ParsedDataUrl b64 = DownloadPolicy.parseDataUrl(
                "data:application/json;charset=utf-8;base64," + encoded.substring(0, 4) + "\n" + encoded.substring(4),
                64);
        assertNotNull(b64);
        assertEquals("application/json", b64.mime);
        assertEquals("hello world", new String(b64.bytes, StandardCharsets.UTF_8));

        DownloadPolicy.ParsedDataUrl pct = DownloadPolicy.parseDataUrl("data:,hi%20roc%21", 64);
        assertNotNull(pct);
        assertEquals("text/plain", pct.mime);
        assertEquals("hi roc!", new String(pct.bytes, StandardCharsets.UTF_8));

        assertNull(DownloadPolicy.parseDataUrl("data:text/plain;base64," + encoded, 4));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain;base64,abc", 64));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain,broken%2", 64));
        assertNull(DownloadPolicy.parseDataUrl("https://example.com/not-data", 64));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain", 64));
    }
}
