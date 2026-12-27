package today.developing.id.launchpad;

import org.junit.Test;

import java.nio.charset.StandardCharsets;
import java.util.Base64;

import static org.junit.Assert.*;

/** Unit tests for DownloadPolicy filename sanitization, same-origin redirects, and bounded data URLs. */
public final class DownloadPolicy0730zTest {
    @Test public void sanitizeFilenameStripsTraversalControlsAndWindowsReservedNames() {
        assertEquals("report.txt", DownloadPolicy.sanitizeFilename("../../etc/report.txt", "fallback.bin"));
        assertEquals("file.bin", DownloadPolicy.sanitizeFilename("C:\\Users\\demo\\file.bin", "fallback.bin"));
        assertEquals("clean name.png", DownloadPolicy.sanitizeFilename("clean\u200B\r\n  name?.png", "fallback.bin"));
        assertEquals("download", DownloadPolicy.sanitizeFilename("...", "///"));

        String reserved = DownloadPolicy.sanitizeFilename("CON.txt", "fallback.bin");
        assertNotEquals("CON.txt", reserved);
        assertTrue(reserved.endsWith(".txt"));
    }

    @Test public void sanitizeHeaderAndMimeEnforceStrictSafetyBounds() {
        assertEquals("attachment; filename=test.zip",
                DownloadPolicy.sanitizeHeaderValue("  attachment;\r\n filename=test.zip\u2028  "));
        assertEquals("", DownloadPolicy.sanitizeHeaderValue(null));

        assertEquals("application/wasm", DownloadPolicy.sanitizeMimeType(" Application/WASM ; charset=utf-8 "));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType("bad mime/type!"));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType(null));
    }

    @Test public void redirectAndByteLimitGuardsFailClosedOnCrossOriginOrOversizeInputs() {
        String base = CatalogRouting.ORIGIN + "/try/player/export.download";
        assertTrue(DownloadPolicy.isAllowedHttpDownload(base));
        assertTrue(DownloadPolicy.isDownloadPath(base));

        String sameOrigin = DownloadPolicy.resolveSameOriginRedirect(base, "/try/files/out.download");
        assertEquals(CatalogRouting.ORIGIN + "/try/files/out.download", sameOrigin);

        assertNull(DownloadPolicy.resolveSameOriginRedirect(base, "https://evil.example/payload.download"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(base, "javascript:alert(1)"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(base, "/try/bad\\path"));

        assertTrue(DownloadPolicy.isWithinByteLimit(1024, 1024, 1024));
        assertTrue(DownloadPolicy.isWithinByteLimit(-1, 512, 1024));
        assertFalse(DownloadPolicy.isWithinByteLimit(2048, 512, 1024));
        assertFalse(DownloadPolicy.isWithinByteLimit(512, 1025, 1024));
        assertFalse(DownloadPolicy.isWithinByteLimit(0, -1, 1024));
    }

    @Test public void parseDataUrlDecodesBoundedBase64AndRejectsOversizedOrMalformedPayloads() {
        byte[] raw = "hello super roc".getBytes(StandardCharsets.UTF_8);
        String encoded = Base64.getEncoder().encodeToString(raw);
        String url = "data:text/plain;charset=utf-8;base64," + encoded;

        DownloadPolicy.ParsedDataUrl parsed = DownloadPolicy.parseDataUrl(url, 64);
        assertNotNull(parsed);
        assertEquals("text/plain", parsed.mime);
        assertArrayEquals(raw, parsed.bytes);

        assertNull("Oversized payload must fail closed", DownloadPolicy.parseDataUrl(url, raw.length - 1));
        assertNull(DownloadPolicy.parseDataUrl("https://example.com/file", 64));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain;base64", 64));
        assertNull(DownloadPolicy.parseDataUrl(url, 0));
    }
}
