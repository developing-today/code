package today.developing.id.launchpad;

import org.junit.Test;

import java.nio.charset.StandardCharsets;

import static org.junit.Assert.*;

public class DownloadPolicy0135zTest {

    @Test
    public void sanitizeFilenameStripsTraversalBidiControlsAndPrefixesWindowsReserved() {
        assertEquals("report.pdf", DownloadPolicy.sanitizeFilename("../../dir/report.pdf", "fallback"));
        assertEquals("report.pdf", DownloadPolicy.sanitizeFilename("C:\\temp\\report.pdf", "fallback"));
        assertEquals("_CON.txt", DownloadPolicy.sanitizeFilename("CON.txt", "fallback"));
        assertEquals("_aux", DownloadPolicy.sanitizeFilename("aux", "fallback"));
        assertEquals("clean.txt", DownloadPolicy.sanitizeFilename("cl\u202Eean\u200B.txt", "fallback"));
        assertEquals("download", DownloadPolicy.sanitizeFilename("...", "///"));
        assertEquals("fallback.bin", DownloadPolicy.sanitizeFilename("   ", "fallback.bin"));
    }

    @Test
    public void sanitizeFilenamePreservesExtensionWhenCappingLengthAndBytes() {
        String longName = "a".repeat(150) + ".json";
        String capped = DownloadPolicy.sanitizeFilename(longName, "fallback");
        assertTrue(capped.endsWith(".json"));
        assertTrue(capped.codePointCount(0, capped.length()) <= DownloadPolicy.MAX_FILENAME_LENGTH);
        assertTrue(capped.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);

        String multibyte = "\u2603".repeat(100) + ".txt";
        String cappedUtf8 = DownloadPolicy.sanitizeFilename(multibyte, "fallback");
        assertTrue(cappedUtf8.endsWith(".txt"));
        assertTrue(cappedUtf8.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);
    }

    @Test
    public void headerMimeAndByteLimitChecksEnforceBounds() {
        assertEquals("inline; filename=test.txt", DownloadPolicy.sanitizeHeaderValue("inline;\r\n filename=test.txt"));
        assertEquals(
                DownloadPolicy.MAX_HEADER_LENGTH,
                DownloadPolicy.sanitizeHeaderValue("x".repeat(DownloadPolicy.MAX_HEADER_LENGTH + 50)).length());
        assertEquals("", DownloadPolicy.sanitizeHeaderValue(null));

        assertEquals("text/plain", DownloadPolicy.sanitizeMimeType("TEXT/PLAIN; charset=utf-8"));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType("bad mime/type"));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType(null));

        assertTrue(DownloadPolicy.isWithinByteLimit(-1, 100, 100));
        assertTrue(DownloadPolicy.isWithinByteLimit(100, 100, 100));
        assertFalse(DownloadPolicy.isWithinByteLimit(101, 50, 100));
        assertFalse(DownloadPolicy.isWithinByteLimit(50, 101, 100));
        assertFalse(DownloadPolicy.isWithinByteLimit(0, -1, 100));
    }

    @Test
    public void sameOriginHttpDownloadAndRedirectChecksRejectCrossOriginAndAuthParams() {
        String base = CatalogRouting.ORIGIN + "/try/files/doc.download";
        assertTrue(DownloadPolicy.isAllowedHttpDownload(base));
        assertTrue(DownloadPolicy.isDownloadPath(base));
        assertFalse(DownloadPolicy.isDownloadPath(CatalogRouting.ORIGIN + "/try/files/doc.txt"));

        assertEquals(
                CatalogRouting.ORIGIN + "/try/files/next.bin",
                DownloadPolicy.resolveSameOriginRedirect(base, "next.bin"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(base, "https://example.com/evil.bin"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(base, "/try/store/?approve-link=1"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(base, "bad\nlocation"));
    }

    @Test
    public void parseDataUrlDecodesBase64AndPercentEncodedWithinBounds() {
        DownloadPolicy.ParsedDataUrl b64 = DownloadPolicy.parseDataUrl("data:text/csv;base64,YSxiCjEsMg==", 64);
        assertNotNull(b64);
        assertEquals("text/csv", b64.mime);
        assertEquals("a,b\n1,2", new String(b64.bytes, StandardCharsets.UTF_8));

        DownloadPolicy.ParsedDataUrl pct = DownloadPolicy.parseDataUrl("data:,hello%20world", 64);
        assertNotNull(pct);
        assertEquals("text/plain", pct.mime);
        assertEquals("hello world", new String(pct.bytes, StandardCharsets.UTF_8));

        assertNull(DownloadPolicy.parseDataUrl("data:text/plain;base64,YSxiCjEsMg==", 3));
        assertNull(DownloadPolicy.parseDataUrl("data:,%ZZ", 64));
        assertNull(DownloadPolicy.parseDataUrl("https://example.com/not-data", 64));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain;base64,abc", 64));
    }
}
