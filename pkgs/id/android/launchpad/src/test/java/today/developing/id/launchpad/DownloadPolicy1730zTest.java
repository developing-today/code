package today.developing.id.launchpad;

import org.junit.Test;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;

import static org.junit.Assert.*;

public final class DownloadPolicy1730zTest {

    @Test
    public void sanitizeFilenameStripsTraversalControlsAndPrefixesWindowsReserved() {
        assertEquals("report.pdf", DownloadPolicy.sanitizeFilename("../../secret/report.pdf", "fallback.bin"));
        assertEquals("report.pdf", DownloadPolicy.sanitizeFilename("C:\\Users\\alice\\report.pdf", "fallback.bin"));
        assertEquals("_CON.txt", DownloadPolicy.sanitizeFilename("CON.txt", "fallback.bin"));
        assertEquals("_nul", DownloadPolicy.sanitizeFilename("nul", "fallback.bin"));
        assertEquals("_COM1.log", DownloadPolicy.sanitizeFilename("COM1.log", "fallback.bin"));
        assertEquals("clean name.txt", DownloadPolicy.sanitizeFilename("clean\u200B\u202E   name:.txt", "fallback.bin"));
        assertEquals("fallback.bin", DownloadPolicy.sanitizeFilename("...///...", "fallback.bin"));
        assertEquals("download", DownloadPolicy.sanitizeFilename(null, "///"));
    }

    @Test
    public void sanitizeFilenameCapsCodePointsAndUtf8BytesWhilePreservingExtension() {
        char[] longAscii = new char[180];
        Arrays.fill(longAscii, 'a');
        String cappedAscii = DownloadPolicy.sanitizeFilename(new String(longAscii) + ".json", "fallback");
        assertTrue(cappedAscii.endsWith(".json"));
        assertTrue(cappedAscii.codePointCount(0, cappedAscii.length()) <= DownloadPolicy.MAX_FILENAME_LENGTH);
        assertTrue(cappedAscii.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);

        StringBuilder multiByte = new StringBuilder();
        for (int i = 0; i < 100; i++) {
            multiByte.append("\u65E5");
        }
        String cappedUtf8 = DownloadPolicy.sanitizeFilename(multiByte.toString() + ".wasm", "fallback");
        assertTrue(cappedUtf8.endsWith(".wasm"));
        assertTrue(cappedUtf8.codePointCount(0, cappedUtf8.length()) <= DownloadPolicy.MAX_FILENAME_LENGTH);
        assertTrue(cappedUtf8.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);
    }

    @Test
    public void sanitizeHeaderValueAndMimeTypeFailClosed() {
        assertEquals("", DownloadPolicy.sanitizeHeaderValue(null));
        assertEquals("attachment; filename=a.txt",
                DownloadPolicy.sanitizeHeaderValue("  attachment;\r\n filename=a.txt\u2028  "));
        char[] hugeHeader = new char[DownloadPolicy.MAX_HEADER_LENGTH + 50];
        Arrays.fill(hugeHeader, 'x');
        assertEquals(DownloadPolicy.MAX_HEADER_LENGTH,
                DownloadPolicy.sanitizeHeaderValue(new String(hugeHeader)).length());

        assertEquals("application/wasm", DownloadPolicy.sanitizeMimeType(" APPLICATION/WASM ; charset=utf-8 "));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType(null));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType("text/html\r\nX-Bad: 1"));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType("invalid"));
    }

    @Test
    public void sameOriginHttpDownloadAndRedirectGuardsRejectUntrustedTargets() {
        String valid = Catalog.ORIGIN + "/try/files/export.download";
        assertTrue(DownloadPolicy.isAllowedHttpDownload(valid));
        assertTrue(DownloadPolicy.isDownloadPath(valid));
        assertFalse(DownloadPolicy.isDownloadPath(Catalog.ORIGIN + "/try/files/export.wasm"));

        assertFalse(DownloadPolicy.isAllowedHttpDownload("https://evil.example/export.download"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload(Catalog.ORIGIN + "/try/files/a\\b.download"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload(Catalog.ORIGIN + "/try/files/a\nb.download"));

        assertEquals(Catalog.ORIGIN + "/try/files/next.download",
                DownloadPolicy.resolveSameOriginRedirect(valid, "/try/files/next.download"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(valid, "https://evil.example/next.download"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(valid, "   "));
        assertNull(DownloadPolicy.resolveSameOriginRedirect("https://evil.example/a", "/b"));
    }

    @Test
    public void byteLimitAndBoundedDataUrlParsingEnforceBounds() {
        assertTrue(DownloadPolicy.isWithinByteLimit(-1L, 100L, 1024L));
        assertTrue(DownloadPolicy.isWithinByteLimit(512L, 512L, 512L));
        assertFalse(DownloadPolicy.isWithinByteLimit(513L, 10L, 512L));
        assertFalse(DownloadPolicy.isWithinByteLimit(10L, 513L, 512L));
        assertFalse(DownloadPolicy.isWithinByteLimit(10L, -1L, 512L));

        DownloadPolicy.ParsedDataUrl b64 = DownloadPolicy.parseDataUrl(
                "data:application/json;base64, eyJvayI6dHJ1ZX0= ", 64);
        assertNotNull(b64);
        assertEquals("application/json", b64.mime);
        assertEquals("{\"ok\":true}", new String(b64.bytes, StandardCharsets.UTF_8));

        DownloadPolicy.ParsedDataUrl pct = DownloadPolicy.parseDataUrl("data:,hello%20world", 64);
        assertNotNull(pct);
        assertEquals("text/plain", pct.mime);
        assertEquals("hello world", new String(pct.bytes, StandardCharsets.UTF_8));

        assertNull(DownloadPolicy.parseDataUrl("data:text/plain;base64,AAAA", 2));
        assertNull(DownloadPolicy.parseDataUrl("data:,abc%2", 64));
        assertNull(DownloadPolicy.parseDataUrl("data:,abc%ZZ", 64));
        assertNull(DownloadPolicy.parseDataUrl("https://example.com", 64));
        assertNull(DownloadPolicy.parseDataUrl("data:,ok", 0));
    }
}
