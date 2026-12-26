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

public final class DownloadPolicy0946zTest {

    @Test
    public void sanitizeFilenameStripsTraversalReservedNamesAndUnsafeChars() {
        assertEquals("report.pdf", DownloadPolicy.sanitizeFilename("../../dir/report.pdf", "fallback.bin"));
        assertEquals("_CON.txt", DownloadPolicy.sanitizeFilename("CON.txt", "fallback.bin"));
        assertEquals("_nul", DownloadPolicy.sanitizeFilename("nul", "fallback.bin"));
        assertEquals("clean name.txt", DownloadPolicy.sanitizeFilename("  clean:*?\"<>|   name.txt  ", "fallback.bin"));
        assertEquals("fallback.bin", DownloadPolicy.sanitizeFilename("...", "fallback.bin"));
        assertEquals("download", DownloadPolicy.sanitizeFilename("...", "..."));
    }

    @Test
    public void sanitizeFilenameCapsLengthWhilePreservingSafeExtension() {
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < 200; i++) sb.append('a');
        sb.append(".json");
        String capped = DownloadPolicy.sanitizeFilename(sb.toString(), "fallback.json");
        assertTrue(capped.endsWith(".json"));
        assertTrue(capped.codePointCount(0, capped.length()) <= DownloadPolicy.MAX_FILENAME_LENGTH);
        assertTrue(capped.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);
    }

    @Test
    public void sanitizeHeaderAndMimeTypeEnforceSafety() {
        assertEquals("", DownloadPolicy.sanitizeHeaderValue(null));
        assertEquals("inline; filename=a.txt", DownloadPolicy.sanitizeHeaderValue("inline;\r\n filename=a.txt\u2028"));

        assertEquals("application/json", DownloadPolicy.sanitizeMimeType("Application/JSON; charset=utf-8"));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType(null));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType("text/plain\r\ninjected"));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType("not-a-mime"));
    }

    @Test
    public void httpDownloadAndSameOriginRedirectEnforceOriginAndAuthGuards() {
        String valid = CatalogRouting.ORIGIN + "/try/files/export.download";
        assertTrue(DownloadPolicy.isAllowedHttpDownload(valid));
        assertTrue(DownloadPolicy.isDownloadPath(valid));
        assertFalse(DownloadPolicy.isDownloadPath(CatalogRouting.ORIGIN + "/try/files/export.txt"));

        assertFalse(DownloadPolicy.isAllowedHttpDownload("https://evil.example/file.download"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload(CatalogRouting.ORIGIN + "/try/a\nb"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload(null));

        assertEquals(
                CatalogRouting.ORIGIN + "/try/files/next.download",
                DownloadPolicy.resolveSameOriginRedirect(valid, "next.download"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(valid, "https://evil.example/next.download"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(valid, "   "));
    }

    @Test
    public void byteLimitsAndDataUrlParsingRespectBounds() {
        assertTrue(DownloadPolicy.isWithinByteLimit(-1, 100, 1024));
        assertTrue(DownloadPolicy.isWithinByteLimit(100, 100, 1024));
        assertFalse(DownloadPolicy.isWithinByteLimit(2048, 100, 1024));
        assertFalse(DownloadPolicy.isWithinByteLimit(100, 1025, 1024));
        assertFalse(DownloadPolicy.isWithinByteLimit(100, -1, 1024));

        byte[] raw = "hello world".getBytes(StandardCharsets.UTF_8);
        String b64 = Base64.getEncoder().encodeToString(raw);
        DownloadPolicy.ParsedDataUrl parsedB64 = DownloadPolicy.parseDataUrl("data:text/plain;base64," + b64, 64);
        assertNotNull(parsedB64);
        assertEquals("text/plain", parsedB64.mime);
        assertArrayEquals(raw, parsedB64.bytes);

        assertNull(DownloadPolicy.parseDataUrl("data:text/plain;base64," + b64, 4));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain;base64,!!!invalid", 64));

        DownloadPolicy.ParsedDataUrl parsedPct = DownloadPolicy.parseDataUrl("data:text/csv,a%2Cb%0A1%2C2", 64);
        assertNotNull(parsedPct);
        assertEquals("text/csv", parsedPct.mime);
        assertEquals("a,b\n1,2", new String(parsedPct.bytes, StandardCharsets.UTF_8));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain,%ZZ", 64));
    }
}
