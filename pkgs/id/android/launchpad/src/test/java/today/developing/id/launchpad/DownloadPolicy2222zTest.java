package today.developing.id.launchpad;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import org.junit.Test;

/** Additive JUnit 4 tests for {@link DownloadPolicy} (Refs #14941). */
public final class DownloadPolicy2222zTest {

    @Test
    public void sanitizeFilenameNeutralizesTraversalReservedNamesAndOverlongInputs() {
        assertEquals("report.pdf", DownloadPolicy.sanitizeFilename("../../dir/report.pdf", "fallback"));
        assertEquals("_CON.txt", DownloadPolicy.sanitizeFilename("CON.txt", "fallback"));
        assertEquals("_nul", DownloadPolicy.sanitizeFilename("nul", "fallback"));
        assertEquals("fallback", DownloadPolicy.sanitizeFilename("   ...   ", "fallback"));
        assertEquals("download", DownloadPolicy.sanitizeFilename("", "///"));
        assertEquals("clean.txt", DownloadPolicy.sanitizeFilename("cl\u202Eean\u0007.txt", "fallback"));

        char[] longBase = new char[200];
        Arrays.fill(longBase, 'a');
        String capped = DownloadPolicy.sanitizeFilename(new String(longBase) + ".json", "fallback");
        assertTrue(capped.endsWith(".json"));
        assertTrue(capped.length() <= DownloadPolicy.MAX_FILENAME_LENGTH);
        assertTrue(capped.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);
    }

    @Test
    public void sanitizeHeaderAndMimeStripControlCharsAndParameters() {
        assertEquals("inline; filename=a.txt", DownloadPolicy.sanitizeHeaderValue("inline;\r\n filename=a.txt\u0000"));
        assertEquals("", DownloadPolicy.sanitizeHeaderValue(null));

        assertEquals("application/json", DownloadPolicy.sanitizeMimeType("Application/JSON; charset=utf-8"));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType("bad mime/type"));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType(null));
    }

    @Test
    public void sameOriginHttpDownloadRedirectAndByteLimitsFailClosed() {
        String valid = Catalog.ORIGIN + "/try/files/archive.download";
        assertTrue(DownloadPolicy.isAllowedHttpDownload(valid));
        assertTrue(DownloadPolicy.isDownloadPath(valid));
        assertFalse(DownloadPolicy.isAllowedHttpDownload("https://evil.example/file.download"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload(Catalog.STORE + "?approve-link=abc"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload(Catalog.STORE + "?native-google=1"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload(Catalog.ORIGIN + "/try/a\\b"));

        assertEquals(
                Catalog.ORIGIN + "/try/files/next.download",
                DownloadPolicy.resolveSameOriginRedirect(valid, "next.download"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(valid, "https://other.example/evil.bin"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(valid, Catalog.STORE + "?pair=1"));

        assertTrue(DownloadPolicy.isWithinByteLimit(1024, 512, 1024));
        assertTrue(DownloadPolicy.isWithinByteLimit(-1, 512, 1024));
        assertFalse(DownloadPolicy.isWithinByteLimit(2048, 512, 1024));
        assertFalse(DownloadPolicy.isWithinByteLimit(512, 1025, 1024));
        assertFalse(DownloadPolicy.isWithinByteLimit(10, -1, 1024));
    }

    @Test
    public void parseDataUrlHandlesBase64PercentEncodingAndRejectsOverflow() {
        DownloadPolicy.ParsedDataUrl b64 = DownloadPolicy.parseDataUrl(
                "data:application/json;base64,eyJvayI6dHJ1ZX0=", 64);
        assertNotNull(b64);
        assertEquals("application/json", b64.mime);
        assertArrayEquals("{\"ok\":true}".getBytes(StandardCharsets.UTF_8), b64.bytes);

        DownloadPolicy.ParsedDataUrl pct = DownloadPolicy.parseDataUrl("data:,hello%20world", 64);
        assertNotNull(pct);
        assertEquals("text/plain", pct.mime);
        assertArrayEquals("hello world".getBytes(StandardCharsets.UTF_8), pct.bytes);

        // Over budget, malformed percent escape, or bad scheme must return null.
        assertNull(DownloadPolicy.parseDataUrl("data:,hello%20world", 4));
        assertNull(DownloadPolicy.parseDataUrl("data:,bad%2", 64));
        assertNull(DownloadPolicy.parseDataUrl("https://example.org/data", 64));
    }
}
