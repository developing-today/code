package today.developing.id.launchpad;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import java.nio.charset.StandardCharsets;
import org.junit.Test;

public final class DownloadPolicy0547zTest {

    @Test
    public void sanitizeFilenameStripsTraversalBidiAndPrefixesWindowsReservedNames() {
        assertEquals("report.pdf", DownloadPolicy.sanitizeFilename("../../dir/report.pdf", "fallback"));
        assertEquals("_CON.txt", DownloadPolicy.sanitizeFilename("CON.txt", "fallback"));
        assertEquals("_nul", DownloadPolicy.sanitizeFilename("nul", "fallback"));
        assertEquals("safe.txt", DownloadPolicy.sanitizeFilename("sa\u202efe.txt", "fallback"));
        assertEquals("fallback", DownloadPolicy.sanitizeFilename("...   ...", "fallback"));
        assertEquals("download", DownloadPolicy.sanitizeFilename(null, "///"));
    }

    @Test
    public void sanitizeHeaderAndMimeTypeEnforceCapsAndSafePatterns() {
        String cleaned = DownloadPolicy.sanitizeHeaderValue("attachment\r\nX-Injected: 1");
        assertEquals("attachmentX-Injected: 1", cleaned);
        assertFalse(cleaned.contains("\r"));
        assertFalse(cleaned.contains("\n"));
        assertEquals("", DownloadPolicy.sanitizeHeaderValue(null));

        assertEquals("text/plain", DownloadPolicy.sanitizeMimeType("TEXT/PLAIN; charset=utf-8"));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType("bad mime/type"));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType(null));
    }

    @Test
    public void sameOriginRedirectsAndDownloadPathsEnforceOriginPolicy() {
        String same = Catalog.ORIGIN + "/files/export.download";
        assertTrue(DownloadPolicy.isAllowedHttpDownload(same));
        assertTrue(DownloadPolicy.isDownloadPath(same));
        assertFalse(DownloadPolicy.isAllowedHttpDownload("https://evil.example/export.download"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload(Catalog.ORIGIN + "/bad\\path"));

        assertEquals(
                Catalog.ORIGIN + "/files/next.download",
                DownloadPolicy.resolveSameOriginRedirect(same, "next.download"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(same, "https://evil.example/next.download"));
    }

    @Test
    public void byteLimitsAndDataUrlParsingEnforceBounds() {
        assertTrue(DownloadPolicy.isWithinByteLimit(-1L, 100L, 100L));
        assertTrue(DownloadPolicy.isWithinByteLimit(50L, 50L, 100L));
        assertFalse(DownloadPolicy.isWithinByteLimit(101L, 10L, 100L));
        assertFalse(DownloadPolicy.isWithinByteLimit(10L, 101L, 100L));

        DownloadPolicy.ParsedDataUrl b64 = DownloadPolicy.parseDataUrl("data:text/plain;base64,SGVsbG8=", 16);
        assertNotNull(b64);
        assertEquals("text/plain", b64.mime);
        assertArrayEquals("Hello".getBytes(StandardCharsets.UTF_8), b64.bytes);

        DownloadPolicy.ParsedDataUrl pct = DownloadPolicy.parseDataUrl("data:text/csv,a%2Cb", 16);
        assertNotNull(pct);
        assertEquals("text/csv", pct.mime);
        assertArrayEquals("a,b".getBytes(StandardCharsets.UTF_8), pct.bytes);

        // Exceeding maxBytes fails closed with null.
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain;base64,SGVsbG8=", 4));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain,abc%2", 16));
    }
}
