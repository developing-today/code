package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/** Pure-JVM JUnit 4 unit tests for {@link DownloadBridgeProtocol} JSON parsing and oversize guards (Refs #5199). */
public final class DownloadBridgeProtocol1337zTest {

    @Test
    public void parseValidStartChunkFinishAbortAndErrorMessages() {
        DownloadBridgeProtocol.BridgeMessage start = DownloadBridgeProtocol.parse(
                "{\"id\":7,\"op\":\"start\",\"name\":\"report\",\"mime\":\"application/pdf\",\"totalBytes\":4096}");
        assertEquals(DownloadBridgeProtocol.Kind.START, start.kind);
        assertEquals(7, start.id);
        assertEquals("report.pdf", start.name);
        assertEquals("application/pdf", start.mime);
        assertEquals(4096L, start.totalBytes);

        DownloadBridgeProtocol.BridgeMessage chunk = DownloadBridgeProtocol.parse(
                "{\"id\":7,\"op\":\"chunk\",\"data\":\"SGVsbG8=\"}");
        assertEquals(DownloadBridgeProtocol.Kind.CHUNK, chunk.kind);
        assertEquals("SGVsbG8=", chunk.chunkBase64);

        DownloadBridgeProtocol.BridgeMessage finish = DownloadBridgeProtocol.parse(
                "{\"id\":7,\"op\":\"finish\"}");
        assertEquals(DownloadBridgeProtocol.Kind.FINISH, finish.kind);

        DownloadBridgeProtocol.BridgeMessage abort = DownloadBridgeProtocol.parse(
                "{\"id\":7,\"op\":\"abort\"}");
        assertEquals(DownloadBridgeProtocol.Kind.ABORT, abort.kind);

        DownloadBridgeProtocol.BridgeMessage err = DownloadBridgeProtocol.parse(
                "{\"id\":7,\"op\":\"error\",\"message\":\"disk full\"}");
        assertEquals(DownloadBridgeProtocol.Kind.ERROR, err.kind);
        assertEquals("disk full", err.error);

        DownloadBridgeProtocol.BridgeMessage emptyErr = DownloadBridgeProtocol.parse(
                "{\"id\":7,\"op\":\"error\",\"message\":\"   \"}");
        assertEquals(DownloadBridgeProtocol.Kind.ERROR, emptyErr.kind);
        assertEquals("Download failed.", emptyErr.error);
    }

    @Test
    public void parseRejectsMissingIdsMalformedJsonBadTotalBytesAndUnsupportedOps() {
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(null).kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse("").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse("{not-json").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse("{\"id\":0,\"op\":\"finish\"}").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse("{\"id\":-3,\"op\":\"finish\"}").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse("{\"id\":1}").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse("{\"id\":1,\"op\":\"nope\"}").kind);

        DownloadBridgeProtocol.BridgeMessage negTotal = DownloadBridgeProtocol.parse(
                "{\"id\":2,\"op\":\"start\",\"totalBytes\":-1}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, negTotal.kind);

        DownloadBridgeProtocol.BridgeMessage hugeTotal = DownloadBridgeProtocol.parse(
                "{\"id\":2,\"op\":\"start\",\"totalBytes\":" + (DownloadPolicy.MAX_STREAM_BYTES + 1L) + "}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, hugeTotal.kind);

        DownloadBridgeProtocol.BridgeMessage emptyChunk = DownloadBridgeProtocol.parse(
                "{\"id\":2,\"op\":\"chunk\",\"data\":\"\"}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, emptyChunk.kind);
    }

    @Test
    public void saveUrlAndSaveDataUrlEnforceOriginAndOversizeScannerInvariants() {
        DownloadBridgeProtocol.BridgeMessage badUrl = DownloadBridgeProtocol.parse(
                "{\"id\":10,\"op\":\"saveUrl\",\"url\":\"https://evil.example/file.zip\"}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, badUrl.kind);

        DownloadBridgeProtocol.BridgeMessage okDataUrl = DownloadBridgeProtocol.parse(
                "{\"id\":11,\"op\":\"saveDataUrl\",\"name\":\"note.txt\",\"dataUrl\":\"data:text/plain;base64,SGVsbG8=\"}");
        assertEquals(DownloadBridgeProtocol.Kind.SAVE_DATA_URL, okDataUrl.kind);
        assertEquals("note.txt", okDataUrl.name);
        assertEquals("data:text/plain;base64,SGVsbG8=", okDataUrl.dataUrl);

        // Oversize message with duplicate "op" key must be rejected by the zero-allocation pre-scanner.
        StringBuilder pad = new StringBuilder(DownloadPolicy.MAX_BRIDGE_MESSAGE_CHARS + 64);
        for (int i = 0; i < DownloadPolicy.MAX_BRIDGE_MESSAGE_CHARS + 32; i++) {
            pad.append('A');
        }
        String dupOp = "{\"id\":12,\"op\":\"saveDataUrl\",\"dataUrl\":\"data:text/plain;base64,"
                + pad + "\",\"op\":\"finish\"}";
        DownloadBridgeProtocol.BridgeMessage dupResult = DownloadBridgeProtocol.parse(dupOp);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, dupResult.kind);

        // Oversize non-saveDataUrl message must also be rejected.
        String hugeChunk = "{\"id\":13,\"op\":\"chunk\",\"data\":\"" + pad + "\"}";
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(hugeChunk).kind);
    }

    @Test
    public void mimeFallbackExtensionsApplyOnlyWhenFilenameHasNoDot() {
        assertEquals(".json", DownloadBridgeProtocol.fallbackExtensionForMime("application/json"));
        assertEquals(".wasm", DownloadBridgeProtocol.fallbackExtensionForMime("application/wasm"));
        assertEquals(".png", DownloadBridgeProtocol.fallbackExtensionForMime("image/png; charset=utf-8"));
        assertEquals("", DownloadBridgeProtocol.fallbackExtensionForMime("application/octet-stream"));

        assertEquals("export.csv", DownloadBridgeProtocol.ensureFilenameWithFallback("export", "text/csv", "download"));
        assertEquals("export.txt", DownloadBridgeProtocol.ensureFilenameWithFallback("export.txt", "text/csv", "download"));
        assertTrue(DownloadBridgeProtocol.ensureFilenameWithFallback(null, "application/zip", "download").endsWith(".zip"));
        assertNull(DownloadBridgeProtocol.parse("{\"id\":14,\"op\":\"abort\"}").name);
    }
}
