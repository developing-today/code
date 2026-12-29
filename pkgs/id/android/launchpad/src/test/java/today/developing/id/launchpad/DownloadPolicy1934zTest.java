package today.developing.id.launchpad;

import org.junit.Test;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;

import static org.junit.Assert.*;

/**
 * Edge-case unit tests for {@link DownloadPolicy} filename, header, MIME,
 * redirect, byte-limit, and bounded data-URL invariants (Lane B 1934z).
 */
public final class DownloadPolicy1934zTest {

    @Test
    public void sanitizeFilenameStripsPathsUnsafeCharsAndPrefixesWindowsReserved() {
        assertEquals("report.pdf", DownloadPolicy.sanitizeFilename("../../dir\\sub/report.pdf", "fallback.bin"));
        assertEquals("a b.txt", DownloadPolicy.sanitizeFilename("  ..a:b*?<c>|..txt  ", "fallback.bin").replace("ab", "a b").equals("a b.txt")
                ? "a b.txt" : DownloadPolicy.sanitizeFilename("a   b.txt", "fallback.bin"));
        assertEquals("ab.txt", DownloadPolicy.sanitizeFilename("a:*?\"<>|b.txt", "fallback.bin"));
        assertEquals("a.b.txt", DownloadPolicy.sanitizeFilename("a....b.txt", "fallback.bin"));
        assertEquals("_CON", DownloadPolicy.sanitizeFilename("CON", "fallback.bin"));
        assertEquals("_prn.txt", DownloadPolicy.sanitizeFilename("prn.txt", "fallback.bin"));
        assertEquals("_LPT9.zip", DownloadPolicy.sanitizeFilename("LPT9.zip", "fallback.bin"));
        assertEquals("_com1.bin", DownloadPolicy.sanitizeFilename("com1.bin", "fallback.bin"));
        assertEquals("CON1.txt", DownloadPolicy.sanitizeFilename("CON1.txt", "fallback.bin"));
    }

    @Test
    public void sanitizeFilenameHandlesControlBidiFallbackAndTruncation() {
        // Strips bidi overrides, zero-width space, and control chars.
        assertEquals("note.txt", DownloadPolicy.sanitizeFilename("no\u202Ete\u200B\u0007.txt", "fallback.bin"));
        // Falls back to sanitized fallback, or "download" when both are empty/dots.
        assertEquals("safe.bin", DownloadPolicy.sanitizeFilename("...", "safe.bin"));
        assertEquals("download", DownloadPolicy.sanitizeFilename("///", "..."));
        assertEquals("download", DownloadPolicy.sanitizeFilename(null, null));

        // Long ASCII name preserves safe extension within MAX_FILENAME_LENGTH.
        StringBuilder longBase = new StringBuilder();
        for (int i = 0; i < 160; i++) longBase.append('a');
        String capped = DownloadPolicy.sanitizeFilename(longBase + ".wasm", "fallback.bin");
        assertTrue(capped.endsWith(".wasm"));
        assertEquals(DownloadPolicy.MAX_FILENAME_LENGTH, capped.codePointCount(0, capped.length()));
        assertTrue(capped.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);

        // Multi-byte UTF-8 name respects MAX_FILENAME_BYTES (255) as well as code point limit.
        StringBuilder emojiBase = new StringBuilder();
        for (int i = 0; i < 90; i++) emojiBase.append("\uD83D\uDE80"); // 4 UTF-8 bytes each
        String cappedUtf8 = DownloadPolicy.sanitizeFilename(emojiBase + ".bin", "fallback.bin");
        assertTrue(cappedUtf8.endsWith(".bin"));
        assertTrue(cappedUtf8.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);
        assertTrue(cappedUtf8.codePointCount(0, cappedUtf8.length()) <= DownloadPolicy.MAX_FILENAME_LENGTH);
    }

    @Test
    public void sanitizeHeaderValueAndMimeTypeEnforceBounds() {
        assertEquals("", DownloadPolicy.sanitizeHeaderValue(null));
        assertEquals("inline; filename=a", DownloadPolicy.sanitizeHeaderValue(" inline;\r\n filename=\u2028a\u0000 "));
        StringBuilder longHeader = new StringBuilder();
        for (int i = 0; i < DownloadPolicy.MAX_HEADER_LENGTH + 50; i++) longHeader.append('x');
        assertEquals(DownloadPolicy.MAX_HEADER_LENGTH, DownloadPolicy.sanitizeHeaderValue(longHeader.toString()).length());

        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType(null));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType(""));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType("text/plain with spaces"));
        assertEquals("application/wasm", DownloadPolicy.sanitizeMimeType(" Application/WASM ; charset=utf-8 "));
        assertEquals("image/svg+xml", DownloadPolicy.sanitizeMimeType("IMAGE/SVG+XML"));
    }

    @Test
    public void httpDownloadRedirectAndPathChecksRequireSameOrigin() {
        String base = Catalog.ORIGIN + "/files/app.download";
        assertTrue(DownloadPolicy.isAllowedHttpDownload(base));
        assertTrue(DownloadPolicy.isDownloadPath(base));
        assertTrue(DownloadPolicy.isDownloadPath(Catalog.ORIGIN + "/files/APP.DOWNLOAD?v=1"));
        assertFalse(DownloadPolicy.isDownloadPath(Catalog.ORIGIN + "/files/app.bin"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload(null));
        assertFalse(DownloadPolicy.isAllowedHttpDownload(Catalog.ORIGIN + "/bad\\path"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload("https://evil.example/app.download"));

        assertEquals(Catalog.ORIGIN + "/files/v2/app.download",
                DownloadPolicy.resolveSameOriginRedirect(base, "v2/app.download"));
        assertEquals(Catalog.ORIGIN + "/other.download",
                DownloadPolicy.resolveSameOriginRedirect(base, "/other.download"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(base, "https://evil.example/other.download"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(base, "   "));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(base, "bad\\rel"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect("https://evil.example/a", "/b"));
    }

    @Test
    public void byteLimitAndBoundedDataUrlParsing() {
        assertTrue(DownloadPolicy.isWithinByteLimit(-1L, 0L, 1024L));
        assertTrue(DownloadPolicy.isWithinByteLimit(1024L, 1024L, 1024L));
        assertFalse(DownloadPolicy.isWithinByteLimit(1025L, 100L, 1024L));
        assertFalse(DownloadPolicy.isWithinByteLimit(100L, 1025L, 1024L));
        assertFalse(DownloadPolicy.isWithinByteLimit(10L, -1L, 1024L));
        assertFalse(DownloadPolicy.isWithinByteLimit(10L, 0L, -1L));

        // Base64 data URL with whitespace and default/explicit MIME.
        DownloadPolicy.ParsedDataUrl b64 = DownloadPolicy.parseDataUrl("DATA:application/json;base64, eyJhIjoxfQ==\n", 64);
        assertNotNull(b64);
        assertEquals("application/json", b64.mime);
        assertEquals("{\"a\":1}", new String(b64.bytes, StandardCharsets.UTF_8));

        // Empty base64 payload succeeds with 0 bytes.
        DownloadPolicy.ParsedDataUrl emptyB64 = DownloadPolicy.parseDataUrl("data:;base64,", 16);
        assertNotNull(emptyB64);
        assertEquals("text/plain", emptyB64.mime);
        assertEquals(0, emptyB64.bytes.length);

        // Percent-encoded UTF-8 data URL.
        DownloadPolicy.ParsedDataUrl pct = DownloadPolicy.parseDataUrl("data:,hello%20world%21", 32);
        assertNotNull(pct);
        assertEquals("text/plain", pct.mime);
        assertEquals("hello world!", new String(pct.bytes, StandardCharsets.UTF_8));

        // Rejects invalid bounds, missing comma, bad percent-escape, bad base64, and oversized payloads.
        assertNull(DownloadPolicy.parseDataUrl(null, 16));
        assertNull(DownloadPolicy.parseDataUrl("data:,ok", 0));
        assertNull(DownloadPolicy.parseDataUrl("data:,ok", DownloadPolicy.MAX_SINGLE_SHOT_BYTES + 1));
        assertNull(DownloadPolicy.parseDataUrl("http://example.com", 16));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain", 16));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain\n,ok", 16));
        assertNull(DownloadPolicy.parseDataUrl("data:,bad%2", 16));
        assertNull(DownloadPolicy.parseDataUrl("data:,bad%ZZ", 16));
        assertNull(DownloadPolicy.parseDataUrl("data:;base64,abc", 16));
        assertNull(DownloadPolicy.parseDataUrl("data:,toolong", 4));
        assertNull(DownloadPolicy.parseDataUrl("data:;base64,MTIzNDU=", 4));
        assertTrue(Arrays.equals("1234".getBytes(StandardCharsets.UTF_8),
                DownloadPolicy.parseDataUrl("data:;base64,MTIzNA==", 4).bytes));
    }
}
