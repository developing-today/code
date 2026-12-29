package today.developing.id.launchpad;

import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/**
 * Pure JVM unit tests for DownloadBridgeProtocol JSON message parsing,
 * operation validation, MIME extension fallback, and size guardrails.
 */
public final class DownloadBridgeProtocol1926zTest {
    @Test
    public void parseStartChunkFinishAbortAndErrorMessagesFollowProtocol() throws Exception {
        String startRaw = new JSONObject()
                .put("id", 12)
                .put("op", "start")
                .put("name", "report")
                .put("mime", "application/json")
                .put("totalBytes", 2048)
                .toString();
        DownloadBridgeProtocol.BridgeMessage start = DownloadBridgeProtocol.parse(startRaw);
        assertEquals(DownloadBridgeProtocol.Kind.START, start.kind);
        assertEquals(12, start.id);
        assertEquals("report.json", start.name);
        assertEquals("application/json", start.mime);
        assertEquals(2048L, start.totalBytes);

        String chunkRaw = new JSONObject()
                .put("id", 12)
                .put("op", "chunk")
                .put("data", "SGVsbG8=")
                .toString();
        DownloadBridgeProtocol.BridgeMessage chunk = DownloadBridgeProtocol.parse(chunkRaw);
        assertEquals(DownloadBridgeProtocol.Kind.CHUNK, chunk.kind);
        assertEquals("SGVsbG8=", chunk.chunkBase64);

        assertEquals(
                DownloadBridgeProtocol.Kind.FINISH,
                DownloadBridgeProtocol.parse("{\"id\":12,\"op\":\"finish\"}").kind);
        assertEquals(
                DownloadBridgeProtocol.Kind.ABORT,
                DownloadBridgeProtocol.parse("{\"id\":12,\"op\":\"abort\"}").kind);

        DownloadBridgeProtocol.BridgeMessage err = DownloadBridgeProtocol.parse(
                "{\"id\":12,\"op\":\"error\",\"message\":\"\"}");
        assertEquals(DownloadBridgeProtocol.Kind.ERROR, err.kind);
        assertEquals("Download failed.", err.error);
    }

    @Test
    public void parseRejectsMissingIdBadOpOversizedTotalAndExternalSaveUrl() throws Exception {
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(null).kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse("").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse("{not-json").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse("{\"id\":0,\"op\":\"finish\"}").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse("{\"id\":1,\"op\":\"bogus\"}").kind);

        String tooBig = new JSONObject()
                .put("id", 3)
                .put("op", "start")
                .put("totalBytes", DownloadPolicy.MAX_STREAM_BYTES + 1L)
                .toString();
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(tooBig).kind);

        String emptyChunk = new JSONObject().put("id", 3).put("op", "chunk").put("data", "").toString();
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(emptyChunk).kind);

        String externalUrl = new JSONObject()
                .put("id", 4)
                .put("op", "saveUrl")
                .put("url", "https://evil.example/payload.bin")
                .toString();
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(externalUrl).kind);

        String sameOriginUrl = new JSONObject()
                .put("id", 5)
                .put("op", "saveUrl")
                .put("url", Catalog.ORIGIN + "/try/store/super/export.json")
                .put("name", "export.json")
                .toString();
        DownloadBridgeProtocol.BridgeMessage saveUrl = DownloadBridgeProtocol.parse(sameOriginUrl);
        assertEquals(DownloadBridgeProtocol.Kind.SAVE_URL, saveUrl.kind);
        assertNotNull(saveUrl.url);
        assertTrue(saveUrl.url.startsWith(Catalog.ORIGIN));
        assertNull(saveUrl.mime);
    }

    @Test
    public void fallbackExtensionAndFilenameHelpersAppendOnlyWhenMissing() {
        assertEquals(".wasm", DownloadBridgeProtocol.fallbackExtensionForMime("application/wasm"));
        assertEquals(".pdf", DownloadBridgeProtocol.fallbackExtensionForMime("application/pdf"));
        assertEquals("", DownloadBridgeProtocol.fallbackExtensionForMime("application/x-unknown-type"));
        assertEquals("notes.md", DownloadBridgeProtocol.ensureFilenameWithFallback("notes", "text/markdown", "download"));
        assertEquals("notes.txt", DownloadBridgeProtocol.ensureFilenameWithFallback("notes.txt", "text/markdown", "download"));
    }
}
