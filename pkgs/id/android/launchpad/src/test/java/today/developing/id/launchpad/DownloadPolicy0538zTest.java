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

/**
 * Pure-JVM JUnit 4 regression and edge-case tests for {@link DownloadPolicy}
 * (Refs #5199).
 */
public final class DownloadPolicy0538zTest {

    @Test
    public void constantsMatchBridgeAndSizeBudgets() {
        assertEquals("id.downloads/v1", DownloadPolicy.BRIDGE_PROTOCOL);
        assertEquals(64 * 1024 * 1024, DownloadPolicy.MAX_STREAM_BYTES);
        assertEquals(16 * 1024 * 1024, DownloadPolicy.MAX_SINGLE_SHOT_BYTES);
        assertEquals(120, DownloadPolicy.MAX_FILENAME_LENGTH);
        assertEquals(255, DownloadPolicy.MAX_FILENAME_BYTES);
        assertEquals(1024, DownloadPolicy.MAX_HEADER_LENGTH);
        assertEquals(3, DownloadPolicy.MAX_REDIRECTS);
        assertEquals(512 * 1024, DownloadPolicy.MAX_BRIDGE_CHUNK_BASE64_CHARS);
        assertEquals(600 * 1024, DownloadPolicy.MAX_BRIDGE_MESSAGE_CHARS);
    }

    @Test
    public void sanitizeFilenameStripsTraversalReservedNamesAndControlChars() {
        assertEquals("report.pdf", DownloadPolicy.sanitizeFilename("../../dir/report.pdf", "fallback.bin"));
        assertEquals("report.pdf", DownloadPolicy.sanitizeFilename("C:\\Users\\test\\report.pdf", "fallback.bin"));
        assertEquals("_CON.txt", DownloadPolicy.sanitizeFilename("CON.txt", "fallback.bin"));
        assertEquals("_nul", DownloadPolicy.sanitizeFilename("nul", "fallback.bin"));
        assertEquals("_COM1.log", DownloadPolicy.sanitizeFilename("COM1.log", "fallback.bin"));
        assertEquals("clean name.txt", DownloadPolicy.sanitizeFilename("  clean\u200B  name\uFEFF.txt  ", "fallback.bin"));
        assertEquals("fallback.bin", DownloadPolicy.sanitizeFilename("...   ...", "fallback.bin"));
        assertEquals("download", DownloadPolicy.sanitizeFilename(null, "..."));
    }

    @Test
    public void sanitizeFilenamePreservesSafeExtensionWhenTruncatingLongNames() {
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < 160; i++) sb.append('a');
        sb.append(".json");

        String capped = DownloadPolicy.sanitizeFilename(sb.toString(), "fallback.json");
        assertTrue(capped.endsWith(".json"));
        assertTrue(capped.codePointCount(0, capped.length()) <= DownloadPolicy.MAX_FILENAME_LENGTH);
        assertTrue(capped.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);
    }

    @Test
    public void sanitizeHeaderValueAndMimeTypeEnforceCapsAndSafeDefaults() {
        assertEquals("hello world", DownloadPolicy.sanitizeHeaderValue("  hello\r\n world\u0000 "));
        StringBuilder huge = new StringBuilder();
        for (int i = 0; i < 1500; i++) huge.append('x');
        assertEquals(DownloadPolicy.MAX_HEADER_LENGTH, DownloadPolicy.sanitizeHeaderValue(huge.toString()).length());

        assertEquals("application/json", DownloadPolicy.sanitizeMimeType("Application/JSON; charset=utf-8"));
        assertEquals("text/plain", DownloadPolicy.sanitizeMimeType("  TEXT/PLAIN  "));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType(null));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType("not a mime"));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType("text/html\r\nX-Inject: 1"));
    }

    @Test
    public void isWithinByteLimitEnforcesDeclaredAndActualBounds() {
        assertTrue(DownloadPolicy.isWithinByteLimit(-1, 0, 1024));
        assertTrue(DownloadPolicy.isWithinByteLimit(1024, 1024, 1024));
        assertFalse(DownloadPolicy.isWithinByteLimit(1025, 100, 1024));
        assertFalse(DownloadPolicy.isWithinByteLimit(100, 1025, 1024));
        assertFalse(DownloadPolicy.isWithinByteLimit(100, -1, 1024));
        assertFalse(DownloadPolicy.isWithinByteLimit(100, 0, -1));
    }

    @Test
    public void parseDataUrlHandlesBase64PercentEncodedAndRejectsOversizedOrMalformed() {
        byte[] payload = "hello-launchpad-0538z".getBytes(StandardCharsets.UTF_8);
        String b64 = Base64.getEncoder().encodeToString(payload);
        DownloadPolicy.ParsedDataUrl parsedB64 = DownloadPolicy.parseDataUrl(
                "data:application/json;base64," + b64, 1024);
        assertNotNull(parsedB64);
        assertEquals("application/json", parsedB64.mime);
        assertArrayEquals(payload, parsedB64.bytes);

        DownloadPolicy.ParsedDataUrl parsedPct = DownloadPolicy.parseDataUrl(
                "data:text/plain,hi%20there%21", 1024);
        assertNotNull(parsedPct);
        assertEquals("text/plain", parsedPct.mime);
        assertEquals("hi there!", new String(parsedPct.bytes, StandardCharsets.UTF_8));

        // Exceeding maxBytes fails closed.
        assertNull(DownloadPolicy.parseDataUrl("data:application/json;base64," + b64, 4));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain,abcdef", 3));
        // Invalid schemes, missing comma, bad percent encoding, or invalid maxBytes.
        assertNull(DownloadPolicy.parseDataUrl("https://example.com/file.bin", 1024));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain", 1024));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain,%ZZ", 1024));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain,ok", 0));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain,ok", DownloadPolicy.MAX_SINGLE_SHOT_BYTES + 1));
    }

    @Test
    public void urlGuardsRejectNullEmptyAndControlOrBackslashCharacters() {
        assertFalse(DownloadPolicy.isAllowedHttpDownload(null));
        assertFalse(DownloadPolicy.isAllowedHttpDownload(""));
        assertFalse(DownloadPolicy.isAllowedHttpDownload("https://id.developing.today/a\\b"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload("https://id.developing.today/a\nb"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(null, "/next"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect("https://id.developing.today/a\\b", "/next"));
    }
}
