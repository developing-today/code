package today.developing.id.launchpad;

import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.*;

/**
 * Pure JVM regression tests for {@link DownloadBridgeProtocol} ({@code id.downloads/v1})
 * message parsing, MIME fallback naming, and oversize {@code saveDataUrl} scanner guards.
 */
public final class DownloadBridgeProtocol0244zTest {
    private static String repeatChar(char c, int count) {
        StringBuilder sb = new StringBuilder(count);
        for (int i = 0; i < count; i++) sb.append(c);
        return sb.toString();
    }

    @Test
    public void startChunkFinishAbortAndErrorOperationsParseCleanly() throws Exception {
        JSONObject startJson = new JSONObject()
                .put("id", 7)
                .put("op", "start")
                .put("name", "report")
                .put("mime", "application/json")
                .put("totalBytes", 2048);
        DownloadBridgeProtocol.BridgeMessage start = DownloadBridgeProtocol.parse(startJson.toString());
        assertEquals(DownloadBridgeProtocol.Kind.START, start.kind);
        assertEquals(7, start.id);
        assertEquals("report.json", start.name);
        assertEquals("application/json", start.mime);
        assertEquals(2048L, start.totalBytes);

        JSONObject chunkJson = new JSONObject()
                .put("id", 7)
                .put("op", "chunk")
                .put("data", "SGVsbG8=");
        DownloadBridgeProtocol.BridgeMessage chunk = DownloadBridgeProtocol.parse(chunkJson.toString());
        assertEquals(DownloadBridgeProtocol.Kind.CHUNK, chunk.kind);
        assertEquals("SGVsbG8=", chunk.chunkBase64);

        DownloadBridgeProtocol.BridgeMessage finish = DownloadBridgeProtocol.parse("{\"id\":7,\"op\":\"finish\"}");
        assertEquals(DownloadBridgeProtocol.Kind.FINISH, finish.kind);

        DownloadBridgeProtocol.BridgeMessage abort = DownloadBridgeProtocol.parse("{\"id\":7,\"op\":\"abort\"}");
        assertEquals(DownloadBridgeProtocol.Kind.ABORT, abort.kind);

        DownloadBridgeProtocol.BridgeMessage errBlank = DownloadBridgeProtocol.parse("{\"id\":7,\"op\":\"error\",\"message\":\"\\r\\n\"}");
        assertEquals(DownloadBridgeProtocol.Kind.ERROR, errBlank.kind);
        assertEquals("Download failed.", errBlank.error);

        String longErr = repeatChar('x', 260);
        DownloadBridgeProtocol.BridgeMessage errCapped = DownloadBridgeProtocol.parse(
                new JSONObject().put("id", 7).put("op", "error").put("message", longErr).toString());
        assertEquals(DownloadBridgeProtocol.Kind.ERROR, errCapped.kind);
        assertEquals(200, errCapped.error.length());
    }

    @Test
    public void startRejectsInvalidOrOutOfRangeTotalBytes() throws Exception {
        JSONObject tooLarge = new JSONObject()
                .put("id", 1)
                .put("op", "start")
                .put("totalBytes", (long) DownloadPolicy.MAX_STREAM_BYTES + 1L);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(tooLarge.toString()).kind);

        JSONObject negative = new JSONObject()
                .put("id", 1)
                .put("op", "start")
                .put("totalBytes", -5);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(negative.toString()).kind);

        JSONObject wrongType = new JSONObject()
                .put("id", 1)
                .put("op", "start")
                .put("totalBytes", "1024");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(wrongType.toString()).kind);
    }

    @Test
    public void saveUrlEnforcesSameOriginHttpsPolicy() throws Exception {
        String sameOrigin = Catalog.ORIGIN + "/try/export/notes.md";
        JSONObject okUrl = new JSONObject()
                .put("id", 3)
                .put("op", "saveUrl")
                .put("url", sameOrigin)
                .put("mime", "text/markdown")
                .put("name", "notes.md");
        DownloadBridgeProtocol.BridgeMessage parsed = DownloadBridgeProtocol.parse(okUrl.toString());
        assertEquals(DownloadBridgeProtocol.Kind.SAVE_URL, parsed.kind);
        assertEquals(sameOrigin, parsed.url);
        assertEquals("text/markdown", parsed.mime);
        assertEquals("notes.md", parsed.name);

        JSONObject externalUrl = new JSONObject()
                .put("id", 4)
                .put("op", "saveUrl")
                .put("url", "https://evil.example/payload.bin");
        DownloadBridgeProtocol.BridgeMessage blocked = DownloadBridgeProtocol.parse(externalUrl.toString());
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, blocked.kind);
        assertEquals(4, blocked.id);
    }

    @Test
    public void oversizeSaveDataUrlScannerAcceptsCleanPayloadAndRejectsSmuggling() {
        int payloadLen = DownloadPolicy.MAX_BRIDGE_MESSAGE_CHARS + 1024;
        String dataUrl = "data:application/octet-stream;base64," + repeatChar('A', payloadLen);

        String validOversize = "{\"id\":9,\"op\":\"saveDataUrl\",\"name\":\"big.bin\",\"dataUrl\":\"" + dataUrl + "\"}";
        DownloadBridgeProtocol.BridgeMessage ok = DownloadBridgeProtocol.parse(validOversize);
        assertEquals(DownloadBridgeProtocol.Kind.SAVE_DATA_URL, ok.kind);
        assertEquals(9, ok.id);
        assertEquals("big.bin", ok.name);
        assertEquals(dataUrl.length(), ok.dataUrl.length());

        // Duplicate top-level "op" key must be rejected before DOM parsing.
        String dupOp = "{\"id\":9,\"op\":\"saveDataUrl\",\"op\":\"chunk\",\"dataUrl\":\"" + dataUrl + "\"}";
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(dupOp).kind);

        // Trailing non-whitespace characters after closing brace must be rejected.
        String trailing = validOversize + " junk";
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(trailing).kind);

        // Non-saveDataUrl oversize message must be rejected.
        String oversizeChunk = "{\"id\":9,\"op\":\"chunk\",\"data\":\"" + repeatChar('A', payloadLen) + "\"}";
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(oversizeChunk).kind);

        // Missing or zero IDs and malformed JSON fail closed.
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse("").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse("{\"id\":0,\"op\":\"finish\"}").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse("{\"id\":2,\"op\":\"unknown\"}").kind);
    }

    @Test
    public void mimeFallbackExtensionHelpersPreserveExistingExtensions() {
        assertEquals(".wasm", DownloadBridgeProtocol.fallbackExtensionForMime("application/wasm"));
        assertEquals(".png", DownloadBridgeProtocol.fallbackExtensionForMime("IMAGE/PNG; charset=utf-8"));
        assertEquals("", DownloadBridgeProtocol.fallbackExtensionForMime("application/x-unknown-custom"));

        assertEquals("bundle.wasm", DownloadBridgeProtocol.ensureFilenameWithFallback("bundle", "application/wasm", "download"));
        assertEquals("already.txt", DownloadBridgeProtocol.ensureFilenameWithFallback("already.txt", "application/json", "download"));
        assertEquals("download.pdf", DownloadBridgeProtocol.ensureFilenameWithFallback("", "application/pdf", "download"));
    }
}
