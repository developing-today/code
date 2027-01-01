package today.developing.id.launchpad;

import org.junit.Test;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/**
 * Pure-JVM unit tests for Android Launchpad {@link DownloadPolicy} and
 * {@link DownloadBridgeProtocol} boundary and security invariants (Refs #1831).
 */
public final class DownloadBridgePolicy0026zTest {
    private static final String SAME_ORIGIN_BASE = Catalog.ORIGIN + "/try/store/";

    @Test
    public void sanitizeFilenamePrefixesWindowsReservedAndCapsMultibyteUtf8() {
        assertEquals("_CON", DownloadPolicy.sanitizeFilename("CON", "fallback"));
        assertEquals("_nul.txt", DownloadPolicy.sanitizeFilename("nul.txt", "fallback"));
        assertEquals("_COM1.json", DownloadPolicy.sanitizeFilename("COM1.json", "fallback"));
        assertEquals("_lpt9.pdf", DownloadPolicy.sanitizeFilename("lpt9.pdf", "fallback"));

        // 4-byte emoji code points must respect the 255-byte UTF-8 ceiling while preserving extension.
        StringBuilder emojis = new StringBuilder();
        for (int i = 0; i < 80; i++) {
            emojis.append("\uD83D\uDE80");
        }
        String capped = DownloadPolicy.sanitizeFilename(emojis + ".png", "fallback.png");
        assertTrue(capped.endsWith(".png"));
        assertTrue(capped.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);
        assertTrue(capped.codePointCount(0, capped.length()) <= DownloadPolicy.MAX_FILENAME_LENGTH);
    }

    @Test
    public void parseDataUrlHandlesBase64WhitespacePercentUtf8AndBounds() {
        DownloadPolicy.ParsedDataUrl b64 = DownloadPolicy.parseDataUrl(
                "data:application/json;charset=utf-8;base64, eyJvayI6 dHJ1ZX0=\n", 64);
        assertNotNull(b64);
        assertEquals("application/json", b64.mime);
        assertEquals("{\"ok\":true}", new String(b64.bytes, StandardCharsets.UTF_8));

        DownloadPolicy.ParsedDataUrl pct = DownloadPolicy.parseDataUrl(
                "data:,hello%20world%21", 32);
        assertNotNull(pct);
        assertEquals("text/plain", pct.mime);
        assertArrayEquals("hello world!".getBytes(StandardCharsets.UTF_8), pct.bytes);

        // Over-limit, malformed percent-encoding, and invalid maxBytes must fail closed.
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain;base64,aGVsbG8=", 4));
        assertNull(DownloadPolicy.parseDataUrl("data:,bad%2Ghex", 32));
        assertNull(DownloadPolicy.parseDataUrl("data:,truncated%2", 32));
        assertNull(DownloadPolicy.parseDataUrl("data:,ok", 0));
        assertNull(DownloadPolicy.parseDataUrl("data:,ok", DownloadPolicy.MAX_SINGLE_SHOT_BYTES + 1));
    }

    @Test
    public void byteLimitsMimeHeaderAndSameOriginRedirectsAreEnforced() {
        assertTrue(DownloadPolicy.isWithinByteLimit(-1L, 1024L, 2048L));
        assertTrue(DownloadPolicy.isWithinByteLimit(2048L, 2048L, 2048L));
        assertFalse(DownloadPolicy.isWithinByteLimit(2049L, 100L, 2048L));
        assertFalse(DownloadPolicy.isWithinByteLimit(100L, 2049L, 2048L));

        assertEquals("text/csv", DownloadPolicy.sanitizeMimeType(" Text/CSV ; charset=utf-8 "));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType("bad mime/type"));
        assertEquals("clean value", DownloadPolicy.sanitizeHeaderValue("clean\r\n value\u2028"));

        String startUrl = SAME_ORIGIN_BASE + "artifact.download";
        assertTrue(DownloadPolicy.isDownloadPath(startUrl));
        assertEquals(
                SAME_ORIGIN_BASE + "next.bin",
                DownloadPolicy.resolveSameOriginRedirect(startUrl, "next.bin"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(startUrl, "https://evil.example/a.bin"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(startUrl, "https://evil.example\\a.bin"));
    }

    @Test
    public void bridgeProtocolParsesCoreOpsAndRejectsOversizeSmuggling() {
        DownloadBridgeProtocol.BridgeMessage start = DownloadBridgeProtocol.parse(
                "{\"id\":7,\"op\":\"start\",\"name\":\"notes\",\"mime\":\"text/markdown\",\"totalBytes\":512}");
        assertEquals(DownloadBridgeProtocol.Kind.START, start.kind);
        assertEquals(7, start.id);
        assertEquals("notes.md", start.name);
        assertEquals("text/markdown", start.mime);
        assertEquals(512L, start.totalBytes);

        DownloadBridgeProtocol.BridgeMessage overTotal = DownloadBridgeProtocol.parse(
                "{\"id\":8,\"op\":\"start\",\"totalBytes\":" + ((long) DownloadPolicy.MAX_STREAM_BYTES + 1L) + "}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, overTotal.kind);

        DownloadBridgeProtocol.BridgeMessage chunk = DownloadBridgeProtocol.parse(
                "{\"id\":7,\"op\":\"chunk\",\"data\":\"aGVsbG8=\"}");
        assertEquals(DownloadBridgeProtocol.Kind.CHUNK, chunk.kind);
        assertEquals("aGVsbG8=", chunk.chunkBase64);

        assertEquals(
                DownloadBridgeProtocol.Kind.FINISH,
                DownloadBridgeProtocol.parse("{\"id\":7,\"op\":\"finish\"}").kind);
        assertEquals(
                DownloadBridgeProtocol.Kind.ABORT,
                DownloadBridgeProtocol.parse("{\"id\":7,\"op\":\"abort\"}").kind);

        // SaveUrl enforces same-origin HTTPS.
        DownloadBridgeProtocol.BridgeMessage okUrl = DownloadBridgeProtocol.parse(
                "{\"id\":9,\"op\":\"saveUrl\",\"url\":\"" + SAME_ORIGIN_BASE + "export.json\",\"name\":\"export.json\"}");
        assertEquals(DownloadBridgeProtocol.Kind.SAVE_URL, okUrl.kind);
        assertEquals("export.json", okUrl.name);

        DownloadBridgeProtocol.BridgeMessage badUrl = DownloadBridgeProtocol.parse(
                "{\"id\":10,\"op\":\"saveUrl\",\"url\":\"https://untrusted.example/export.json\"}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, badUrl.kind);

        // Oversize message with duplicate "op" key is rejected by zero-allocation scanner.
        char[] pad = new char[DownloadPolicy.MAX_BRIDGE_MESSAGE_CHARS + 128];
        Arrays.fill(pad, 'A');
        String smuggled = "{\"id\":11,\"op\":\"saveDataUrl\",\"dataUrl\":\"data:text/plain;base64,"
                + new String(pad) + "\",\"op\":\"start\"}";
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(smuggled).kind);

        // Valid oversize saveDataUrl passes the fast scanner and parses cleanly.
        String validLarge = "{\"id\":12,\"op\":\"saveDataUrl\",\"name\":\"big.bin\",\"dataUrl\":\"data:application/octet-stream;base64,"
                + new String(pad) + "\"}";
        DownloadBridgeProtocol.BridgeMessage parsedLarge = DownloadBridgeProtocol.parse(validLarge);
        assertEquals(DownloadBridgeProtocol.Kind.SAVE_DATA_URL, parsedLarge.kind);
        assertEquals(12, parsedLarge.id);
        assertEquals("big.bin", parsedLarge.name);

        // Empty error message falls back to default text.
        DownloadBridgeProtocol.BridgeMessage err = DownloadBridgeProtocol.parse(
                "{\"id\":13,\"op\":\"error\",\"message\":\"   \"}");
        assertEquals(DownloadBridgeProtocol.Kind.ERROR, err.kind);
        assertEquals("Download failed.", err.error);
    }
}
