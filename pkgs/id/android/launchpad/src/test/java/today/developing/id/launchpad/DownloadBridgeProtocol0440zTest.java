package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/**
 * Hardening unit tests for {@link DownloadBridgeProtocol} ({@code id.downloads/v1}) covering
 * zero-allocation oversize pre-scan guards, numeric ID/size boundaries, MIME fallback extensions,
 * and surrogate-safe error truncation.
 */
public final class DownloadBridgeProtocol0440zTest {
    private static String repeatChar(char c, int count) {
        StringBuilder sb = new StringBuilder(count);
        for (int i = 0; i < count; i++) sb.append(c);
        return sb.toString();
    }

    @Test
    public void parseValidatesPositiveIntIdBoundaries() {
        DownloadBridgeProtocol.BridgeMessage maxInt = DownloadBridgeProtocol.parse(
                "{\"id\":" + Integer.MAX_VALUE + ",\"op\":\"finish\"}");
        assertEquals(DownloadBridgeProtocol.Kind.FINISH, maxInt.kind);
        assertEquals(Integer.MAX_VALUE, maxInt.id);

        long overflowId = (long) Integer.MAX_VALUE + 1L;
        DownloadBridgeProtocol.BridgeMessage overflow = DownloadBridgeProtocol.parse(
                "{\"id\":" + overflowId + ",\"op\":\"finish\"}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, overflow.kind);
        assertEquals(0, overflow.id);

        DownloadBridgeProtocol.BridgeMessage fractional = DownloadBridgeProtocol.parse(
                "{\"id\":1.5,\"op\":\"finish\"}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, fractional.kind);
    }

    @Test
    public void parseStartAcceptsZeroAndMaxStreamBytesAndNullTotalBytes() {
        DownloadBridgeProtocol.BridgeMessage zero = DownloadBridgeProtocol.parse(
                "{\"id\":1,\"op\":\"start\",\"name\":\"empty\",\"mime\":\"text/plain\",\"totalBytes\":0}");
        assertEquals(DownloadBridgeProtocol.Kind.START, zero.kind);
        assertEquals("empty.txt", zero.name);
        assertEquals(0L, zero.totalBytes);

        DownloadBridgeProtocol.BridgeMessage max = DownloadBridgeProtocol.parse(
                "{\"id\":2,\"op\":\"start\",\"name\":\"big.bin\",\"totalBytes\":"
                        + DownloadPolicy.MAX_STREAM_BYTES + "}");
        assertEquals(DownloadBridgeProtocol.Kind.START, max.kind);
        assertEquals(DownloadPolicy.MAX_STREAM_BYTES, max.totalBytes);

        DownloadBridgeProtocol.BridgeMessage nullTotal = DownloadBridgeProtocol.parse(
                "{\"id\":3,\"op\":\"start\",\"name\":\"stream\",\"mime\":\"application/pdf\",\"totalBytes\":null}");
        assertEquals(DownloadBridgeProtocol.Kind.START, nullTotal.kind);
        assertEquals("stream.pdf", nullTotal.name);
        assertEquals(-1L, nullTotal.totalBytes);
    }

    @Test
    public void parseChunkEnforcesExactBase64CharBoundary() {
        String exactCap = repeatChar('A', DownloadPolicy.MAX_BRIDGE_CHUNK_BASE64_CHARS);
        DownloadBridgeProtocol.BridgeMessage ok = DownloadBridgeProtocol.parse(
                "{\"id\":10,\"op\":\"chunk\",\"data\":\"" + exactCap + "\"}");
        assertEquals(DownloadBridgeProtocol.Kind.CHUNK, ok.kind);
        assertEquals(DownloadPolicy.MAX_BRIDGE_CHUNK_BASE64_CHARS, ok.chunkBase64.length());

        String overCap = repeatChar('A', DownloadPolicy.MAX_BRIDGE_CHUNK_BASE64_CHARS + 1);
        DownloadBridgeProtocol.BridgeMessage rejected = DownloadBridgeProtocol.parse(
                "{\"id\":11,\"op\":\"chunk\",\"data\":\"" + overCap + "\"}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, rejected.kind);
    }

    @Test
    public void parseOversizeSaveDataUrlAcceptsValidPayloadAndRejectsMalformedVariants() {
        String payload = "data:application/octet-stream;base64,"
                + repeatChar('A', DownloadPolicy.MAX_BRIDGE_MESSAGE_CHARS + 128);
        String valid = "{\"id\":42,\"op\":\"saveDataUrl\",\"name\":\"blob.bin\",\"dataUrl\":\""
                + payload + "\"}";
        DownloadBridgeProtocol.BridgeMessage parsed = DownloadBridgeProtocol.parse(valid);
        assertEquals(DownloadBridgeProtocol.Kind.SAVE_DATA_URL, parsed.kind);
        assertEquals(42, parsed.id);
        assertEquals("blob.bin", parsed.name);
        assertEquals(payload, parsed.dataUrl);

        // Leading whitespace + non-leading op header past 128-char prefix must be rejected.
        String lateOp = "{\"name\":\"" + repeatChar('x', 140) + "\",\"id\":43,\"op\":\"saveDataUrl\",\"dataUrl\":\""
                + payload + "\"}";
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(lateOp).kind);

        // Comment-like tokens, single quotes, semicolons, escaped keys, and trailing garbage fail pre-scan.
        String withSlashComment = "{\"id\":44,\"op\":\"saveDataUrl\",/*c*/\"dataUrl\":\"" + payload + "\"}";
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(withSlashComment).kind);

        String withHashComment = "{\"id\":45,\"op\":\"saveDataUrl\",#c\n\"dataUrl\":\"" + payload + "\"}";
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(withHashComment).kind);

        String withSemicolon = "{\"id\":46,\"op\":\"saveDataUrl\";\"dataUrl\":\"" + payload + "\"}";
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(withSemicolon).kind);

        String withEscapedKey = "{\"id\":47,\"op\":\"saveDataUrl\",\"data\\u0055rl\":\"" + payload + "\"}";
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(withEscapedKey).kind);

        String withTrailingGarbage = valid + " trailing";
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(withTrailingGarbage).kind);

        String withUnquotedKey = "{\"id\":48,\"op\":\"saveDataUrl\",dataUrl:\"" + payload + "\"}";
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(withUnquotedKey).kind);
    }

    @Test
    public void parseSaveUrlHandlesOptionalNameAndWhitespaceMime() {
        String url = Catalog.ORIGIN + "/try/file.wasm";
        DownloadBridgeProtocol.BridgeMessage minimal = DownloadBridgeProtocol.parse(
                "{\"id\":50,\"op\":\"saveUrl\",\"url\":\"" + url + "\",\"mime\":\"   \"}");
        assertEquals(DownloadBridgeProtocol.Kind.SAVE_URL, minimal.kind);
        assertEquals(url, minimal.url);
        assertNull(minimal.mime);
        assertNull(minimal.name);

        DownloadBridgeProtocol.BridgeMessage missingUrl = DownloadBridgeProtocol.parse(
                "{\"id\":51,\"op\":\"saveUrl\"}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, missingUrl.kind);

        DownloadBridgeProtocol.BridgeMessage httpUrl = DownloadBridgeProtocol.parse(
                "{\"id\":52,\"op\":\"saveUrl\",\"url\":\"http://developing.today/try/file.wasm\"}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, httpUrl.kind);
    }

    @Test
    public void parseErrorTruncatesSafelyOnSurrogatePairCodePoints() {
        StringBuilder emojis = new StringBuilder();
        for (int i = 0; i < 210; i++) emojis.append("\uD83D\uDE80");
        DownloadBridgeProtocol.BridgeMessage msg = DownloadBridgeProtocol.parse(
                "{\"id\":60,\"op\":\"error\",\"message\":\"" + emojis + "\"}");
        assertEquals(DownloadBridgeProtocol.Kind.ERROR, msg.kind);
        assertNotNull(msg.error);
        assertEquals(200, msg.error.codePointCount(0, msg.error.length()));
        // Last char must be a complete low surrogate, never an unpaired high surrogate.
        assertFalse(Character.isHighSurrogate(msg.error.charAt(msg.error.length() - 1)));
    }

    @Test
    public void fallbackExtensionCoversKnownMimeTableAndParameters() {
        assertEquals(".pdf", DownloadBridgeProtocol.fallbackExtensionForMime("application/pdf"));
        assertEquals(".zip", DownloadBridgeProtocol.fallbackExtensionForMime("application/zip"));
        assertEquals(".html", DownloadBridgeProtocol.fallbackExtensionForMime("text/html; charset=utf-8"));
        assertEquals(".md", DownloadBridgeProtocol.fallbackExtensionForMime("TEXT/MARKDOWN"));
        assertEquals(".webp", DownloadBridgeProtocol.fallbackExtensionForMime("image/webp"));
        assertEquals(".mp3", DownloadBridgeProtocol.fallbackExtensionForMime("audio/mpeg"));
        assertEquals(".mp4", DownloadBridgeProtocol.fallbackExtensionForMime("video/mp4"));
        assertEquals(".webm", DownloadBridgeProtocol.fallbackExtensionForMime("video/webm"));
        assertTrue(DownloadBridgeProtocol.fallbackExtensionForMime(null).isEmpty());
        assertEquals("notes.md",
                DownloadBridgeProtocol.ensureFilenameWithFallback("notes", "text/markdown", "download"));
    }
}
