package today.developing.id.launchpad;

import org.junit.Test;

import java.nio.charset.StandardCharsets;
import java.util.Base64;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

public final class DownloadPolicy1143zTest {

    @Test
    public void sanitizeFilenameStripsTraversalBidiReservedNamesAndCapsLength() {
        assertEquals("report.pdf", DownloadPolicy.sanitizeFilename("../../dir/report.pdf", "fallback.bin"));
        assertEquals("file.txt", DownloadPolicy.sanitizeFilename("C:\\evil\\path\\file.txt", "fallback.bin"));
        assertEquals("hello world.txt", DownloadPolicy.sanitizeFilename("  hello\u202E\u200B   world?.txt  ", "fallback.bin"));
        assertEquals("_CON.txt", DownloadPolicy.sanitizeFilename("CON.txt", "fallback.bin"));
        assertEquals("_lpt9", DownloadPolicy.sanitizeFilename("lpt9", "fallback.bin"));
        assertEquals("download", DownloadPolicy.sanitizeFilename("...", "   "));

        StringBuilder longBase = new StringBuilder();
        for (int i = 0; i < 160; i++) longBase.append('a');
        String capped = DownloadPolicy.sanitizeFilename(longBase.toString() + ".json", "fallback");
        assertTrue(capped.endsWith(".json"));
        assertTrue(capped.codePointCount(0, capped.length()) <= DownloadPolicy.MAX_FILENAME_LENGTH);
        assertTrue(capped.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);
    }

    @Test
    public void sanitizeHeaderAndMimeTypeRejectInjectionAndNormalize() {
        assertEquals("", DownloadPolicy.sanitizeHeaderValue(null));
        assertEquals("inline; filename=a.txt", DownloadPolicy.sanitizeHeaderValue("  inline;\r\n filename=a.txt\u2028  "));
        StringBuilder huge = new StringBuilder();
        for (int i = 0; i < DownloadPolicy.MAX_HEADER_LENGTH + 50; i++) huge.append('x');
        assertEquals(DownloadPolicy.MAX_HEADER_LENGTH, DownloadPolicy.sanitizeHeaderValue(huge.toString()).length());

        assertEquals("application/json", DownloadPolicy.sanitizeMimeType("  Application/JSON ; charset=utf-8 "));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType(null));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType("not a mime"));
    }

    @Test
    public void httpDownloadAndRedirectChecksEnforceSameOriginAndLimits() {
        String base = CatalogRouting.ORIGIN + "/try/store/file.download";
        assertTrue(DownloadPolicy.isAllowedHttpDownload(base));
        assertTrue(DownloadPolicy.isDownloadPath(base));
        assertFalse(DownloadPolicy.isAllowedHttpDownload("https://evil.example/file.download"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload(base + "\nX-Injected: 1"));
        assertFalse(DownloadPolicy.isDownloadPath(CatalogRouting.ORIGIN + "/try/store/file.txt"));

        assertEquals(
                CatalogRouting.ORIGIN + "/try/store/next.download",
                DownloadPolicy.resolveSameOriginRedirect(base, "next.download"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(base, "https://evil.example/steal.download"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(base, "bad\\path"));

        assertTrue(DownloadPolicy.isWithinByteLimit(-1, 512, 1024));
        assertTrue(DownloadPolicy.isWithinByteLimit(1024, 1024, 1024));
        assertFalse(DownloadPolicy.isWithinByteLimit(2048, 100, 1024));
        assertFalse(DownloadPolicy.isWithinByteLimit(100, 1025, 1024));
        assertFalse(DownloadPolicy.isWithinByteLimit(0, -1, 1024));
    }

    @Test
    public void parseDataUrlHandlesBoundedBase64AndPercentEncodedPayloads() {
        byte[] raw = "hello launchpad!".getBytes(StandardCharsets.UTF_8);
        String b64 = Base64.getEncoder().encodeToString(raw);
        DownloadPolicy.ParsedDataUrl parsedB64 = DownloadPolicy.parseDataUrl("data:application/json;base64," + b64, 64);
        assertNotNull(parsedB64);
        assertEquals("application/json", parsedB64.mime);
        assertArrayEquals(raw, parsedB64.bytes);

        // Over-limit base64 fails closed.
        assertNull(DownloadPolicy.parseDataUrl("data:application/json;base64," + b64, 4));
        // Invalid base64 length fails closed.
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain;base64,abc", 64));

        // Percent-encoded UTF-8 payload.
        DownloadPolicy.ParsedDataUrl parsedPct = DownloadPolicy.parseDataUrl("data:,hi%20there%21", 64);
        assertNotNull(parsedPct);
        assertEquals("text/plain", parsedPct.mime);
        assertEquals("hi there!", new String(parsedPct.bytes, StandardCharsets.UTF_8));

        // Truncated percent escape and non-data URL fail closed.
        assertNull(DownloadPolicy.parseDataUrl("data:,bad%2", 64));
        assertNull(DownloadPolicy.parseDataUrl("https://example.com/a", 64));
        assertNull(DownloadPolicy.parseDataUrl("data:,ok", 0));
    }
}
