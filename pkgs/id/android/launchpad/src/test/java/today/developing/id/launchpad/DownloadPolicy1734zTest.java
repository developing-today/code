package today.developing.id.launchpad;

import java.nio.charset.StandardCharsets;
import org.junit.Test;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/** Pure-JVM JUnit 4 tests for {@link DownloadPolicy} sanitization, URL, and data-URL rules. */
public final class DownloadPolicy1734zTest {

    @Test
    public void sanitizeFilenameStripsPathsControlsAndReservedWindowsNames() {
        assertEquals("passwd", DownloadPolicy.sanitizeFilename("../../etc/passwd", "download.bin"));
        assertEquals("report.pdf", DownloadPolicy.sanitizeFilename("C:\\Users\\alice\\report.pdf", "download.bin"));
        assertEquals("_CON.txt", DownloadPolicy.sanitizeFilename("CON.txt", "download.bin"));
        assertEquals("_nul", DownloadPolicy.sanitizeFilename("nul", "download.bin"));
        assertEquals("_COM1.log", DownloadPolicy.sanitizeFilename("COM1.log", "download.bin"));
        assertEquals("download.bin", DownloadPolicy.sanitizeFilename(null, "download.bin"));
        assertEquals("download.bin", DownloadPolicy.sanitizeFilename("   ", "download.bin"));
        assertEquals("download.bin", DownloadPolicy.sanitizeFilename("...", "download.bin"));

        StringBuilder longStem = new StringBuilder();
        for (int i = 0; i < 200; i++) {
            longStem.append('a');
        }
        String capped = DownloadPolicy.sanitizeFilename(longStem + ".json", "download.bin");
        assertTrue(capped.endsWith(".json"));
        assertTrue(capped.codePointCount(0, capped.length()) <= DownloadPolicy.MAX_FILENAME_LENGTH);
        assertTrue(capped.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);
    }

    @Test
    public void sanitizeHeaderValueStripsControlsAndCapsLength() {
        assertEquals("", DownloadPolicy.sanitizeHeaderValue(null));
        String cleaned = DownloadPolicy.sanitizeHeaderValue("hello\r\nX-Injected: 1\u0000");
        assertFalse(cleaned.contains("\r"));
        assertFalse(cleaned.contains("\n"));
        assertFalse(cleaned.contains("\u0000"));

        StringBuilder oversized = new StringBuilder();
        for (int i = 0; i < DownloadPolicy.MAX_HEADER_LENGTH + 50; i++) {
            oversized.append('x');
        }
        assertEquals(DownloadPolicy.MAX_HEADER_LENGTH,
                DownloadPolicy.sanitizeHeaderValue(oversized.toString()).length());
    }

    @Test
    public void sanitizeMimeTypeNormalizesParametersAndFallsBack() {
        assertEquals("text/html", DownloadPolicy.sanitizeMimeType("TEXT/HTML; charset=UTF-8"));
        assertEquals("application/json", DownloadPolicy.sanitizeMimeType("  application/json  "));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType(null));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType(""));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType("not-a-mime"));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType("text/plain bad"));
    }

    @Test
    public void isAllowedHttpDownloadAndDownloadPathEnforceOriginAndAuthExclusions() {
        String downloadUrl = Catalog.ORIGIN + "/try/pages/export.download";
        String upperDownloadUrl = Catalog.ORIGIN + "/try/pages/export.DOWNLOAD";
        String regularUrl = Catalog.ORIGIN + "/try/pages/export.txt";

        assertTrue(DownloadPolicy.isAllowedHttpDownload(downloadUrl));
        assertTrue(DownloadPolicy.isDownloadPath(downloadUrl));
        assertTrue(DownloadPolicy.isDownloadPath(upperDownloadUrl));
        assertTrue(DownloadPolicy.isAllowedHttpDownload(regularUrl));
        assertFalse(DownloadPolicy.isDownloadPath(regularUrl));

        assertFalse(DownloadPolicy.isAllowedHttpDownload("https://example.com/export.download"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload(Catalog.STORE + "?android=1"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload(Catalog.STORE + "?pair=1"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload(Catalog.STORE + "?approve-link=abc"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload(Catalog.ORIGIN + "/try/pages/a\\b"));
    }

    @Test
    public void resolveSameOriginRedirectAllowsRelativeAndBlocksCrossOrigin() {
        String current = Catalog.ORIGIN + "/try/pages/start";
        assertEquals(Catalog.ORIGIN + "/try/pages/next.download",
                DownloadPolicy.resolveSameOriginRedirect(current, "/try/pages/next.download"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(current, "https://evil.example/file.bin"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect("https://evil.example/start", "/next"));
    }

    @Test
    public void isWithinByteLimitValidatesDeclaredAndActualBounds() {
        assertTrue(DownloadPolicy.isWithinByteLimit(-1L, 100L, 100L));
        assertFalse(DownloadPolicy.isWithinByteLimit(-1L, 101L, 100L));
        assertTrue(DownloadPolicy.isWithinByteLimit(50L, 50L, 100L));
        assertFalse(DownloadPolicy.isWithinByteLimit(101L, 50L, 100L));
        assertFalse(DownloadPolicy.isWithinByteLimit(50L, -1L, 100L));
    }

    @Test
    public void parseDataUrlHandlesBase64PercentEncodingAndLimits() {
        DownloadPolicy.ParsedDataUrl b64 = DownloadPolicy.parseDataUrl(
                "data:text/plain;base64,SGVsbG8=", 64);
        assertNotNull(b64);
        assertEquals("text/plain", b64.mime);
        assertArrayEquals("Hello".getBytes(StandardCharsets.UTF_8), b64.bytes);

        DownloadPolicy.ParsedDataUrl pct = DownloadPolicy.parseDataUrl(
                "data:,Hello%20World", 64);
        assertNotNull(pct);
        assertEquals("text/plain", pct.mime);
        assertArrayEquals("Hello World".getBytes(StandardCharsets.UTF_8), pct.bytes);

        assertNull(DownloadPolicy.parseDataUrl("data:text/plain;base64,SGVsbG8=", 4));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain;base64,abc", 64));
        assertNull(DownloadPolicy.parseDataUrl("https://example.com/file", 64));
        assertNull(DownloadPolicy.parseDataUrl(null, 64));
    }
}
