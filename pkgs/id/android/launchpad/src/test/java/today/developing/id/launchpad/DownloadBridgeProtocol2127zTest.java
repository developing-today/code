package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/**
 * Unit tests for {@link DownloadBridgeProtocol} JSON message parsing, oversize saveDataUrl
 * pre-scan guards, and MIME fallback filename normalization.
 */
public final class DownloadBridgeProtocol2127zTest {
    @Test
    public void parseRejectsNullEmptyMalformedAndInvalidIds() {
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(null).kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse("").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse("{not-json").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID,
                DownloadBridgeProtocol.parse("{\"id\":0,\"op\":\"finish\"}").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID,
                DownloadBridgeProtocol.parse("{\"id\":-5,\"op\":\"finish\"}").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID,
                DownloadBridgeProtocol.parse("{\"id\":\"1\",\"op\":\"finish\"}").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID,
                DownloadBridgeProtocol.parse("{\"id\":1}").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID,
                DownloadBridgeProtocol.parse("{\"id\":2,\"op\":\"unknownOp\"}").kind);
    }

    @Test
    public void parseStartValidatesTotalBytesAndAppliesMimeFallbackExtension() {
        DownloadBridgeProtocol.BridgeMessage msg = DownloadBridgeProtocol.parse(
                "{\"id\":7,\"op\":\"start\",\"name\":\"report\",\"mime\":\"application/json\",\"totalBytes\":1024}");
        assertEquals(DownloadBridgeProtocol.Kind.START, msg.kind);
        assertEquals(7, msg.id);
        assertEquals("report.json", msg.name);
        assertEquals("application/json", msg.mime);
        assertEquals(1024L, msg.totalBytes);

        DownloadBridgeProtocol.BridgeMessage noTotal = DownloadBridgeProtocol.parse(
                "{\"id\":8,\"op\":\"start\",\"name\":\"archive.tar.gz\",\"mime\":\"application/gzip\"}");
        assertEquals(DownloadBridgeProtocol.Kind.START, noTotal.kind);
        assertEquals("archive.tar.gz", noTotal.name);
        assertEquals(-1L, noTotal.totalBytes);

        DownloadBridgeProtocol.BridgeMessage badType = DownloadBridgeProtocol.parse(
                "{\"id\":9,\"op\":\"start\",\"totalBytes\":\"123\"}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, badType.kind);

        long overLimit = (long) DownloadPolicy.MAX_STREAM_BYTES + 1L;
        DownloadBridgeProtocol.BridgeMessage tooLarge = DownloadBridgeProtocol.parse(
                "{\"id\":10,\"op\":\"start\",\"totalBytes\":" + overLimit + "}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, tooLarge.kind);

        DownloadBridgeProtocol.BridgeMessage negative = DownloadBridgeProtocol.parse(
                "{\"id\":11,\"op\":\"start\",\"totalBytes\":-1}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, negative.kind);
    }

    @Test
    public void parseChunkFinishAbortAndErrorCoverLifecycleOps() {
        DownloadBridgeProtocol.BridgeMessage chunk = DownloadBridgeProtocol.parse(
                "{\"id\":3,\"op\":\"chunk\",\"data\":\"SGVsbG8=\"}");
        assertEquals(DownloadBridgeProtocol.Kind.CHUNK, chunk.kind);
        assertEquals("SGVsbG8=", chunk.chunkBase64);

        assertEquals(DownloadBridgeProtocol.Kind.INVALID,
                DownloadBridgeProtocol.parse("{\"id\":3,\"op\":\"chunk\",\"data\":\"\"}").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID,
                DownloadBridgeProtocol.parse("{\"id\":3,\"op\":\"chunk\"}").kind);

        assertEquals(DownloadBridgeProtocol.Kind.FINISH,
                DownloadBridgeProtocol.parse("{\"id\":4,\"op\":\"finish\"}").kind);
        assertEquals(DownloadBridgeProtocol.Kind.ABORT,
                DownloadBridgeProtocol.parse("{\"id\":5,\"op\":\"abort\"}").kind);

        DownloadBridgeProtocol.BridgeMessage errDefault = DownloadBridgeProtocol.parse(
                "{\"id\":6,\"op\":\"error\",\"message\":\"   \"}");
        assertEquals(DownloadBridgeProtocol.Kind.ERROR, errDefault.kind);
        assertEquals("Download failed.", errDefault.error);

        StringBuilder longErr = new StringBuilder(260);
        for (int i = 0; i < 250; i++) longErr.append('x');
        DownloadBridgeProtocol.BridgeMessage errTrimmed = DownloadBridgeProtocol.parse(
                "{\"id\":6,\"op\":\"error\",\"message\":\"" + longErr + "\"}");
        assertEquals(DownloadBridgeProtocol.Kind.ERROR, errTrimmed.kind);
        assertNotNull(errTrimmed.error);
        assertTrue(errTrimmed.error.length() <= 200);
    }

    @Test
    public void parseSaveUrlAndSaveDataUrlEnforceOriginAndSizeGuards() {
        DownloadBridgeProtocol.BridgeMessage goodUrl = DownloadBridgeProtocol.parse(
                "{\"id\":12,\"op\":\"saveUrl\",\"url\":\"" + Catalog.ORIGIN
                        + "/try/sample.txt\",\"mime\":\"text/plain\",\"name\":\"sample.txt\"}");
        assertEquals(DownloadBridgeProtocol.Kind.SAVE_URL, goodUrl.kind);
        assertEquals(Catalog.ORIGIN + "/try/sample.txt", goodUrl.url);
        assertEquals("text/plain", goodUrl.mime);
        assertEquals("sample.txt", goodUrl.name);

        DownloadBridgeProtocol.BridgeMessage badOrigin = DownloadBridgeProtocol.parse(
                "{\"id\":13,\"op\":\"saveUrl\",\"url\":\"https://evil.example/file.bin\"}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, badOrigin.kind);

        DownloadBridgeProtocol.BridgeMessage dataUrl = DownloadBridgeProtocol.parse(
                "{\"id\":14,\"op\":\"saveDataUrl\",\"name\":\"note.txt\",\"dataUrl\":\"data:text/plain;base64,SGk=\"}");
        assertEquals(DownloadBridgeProtocol.Kind.SAVE_DATA_URL, dataUrl.kind);
        assertEquals("note.txt", dataUrl.name);
        assertEquals("data:text/plain;base64,SGk=", dataUrl.dataUrl);
        assertNull(dataUrl.error);
    }

    @Test
    public void oversizeNonSaveDataUrlAndDuplicateOpAreRejectedBeforeDomParse() {
        StringBuilder pad = new StringBuilder(DownloadPolicy.MAX_BRIDGE_MESSAGE_CHARS + 64);
        for (int i = 0; i < DownloadPolicy.MAX_BRIDGE_MESSAGE_CHARS + 32; i++) pad.append('a');

        String oversizeStart = "{\"id\":20,\"op\":\"start\",\"name\":\"" + pad + "\"}";
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(oversizeStart).kind);

        String duplicateOp = "{\"id\":21,\"op\":\"saveDataUrl\",\"dataUrl\":\"data:text/plain;base64,"
                + pad + "\",\"op\":\"start\"}";
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(duplicateOp).kind);
    }

    @Test
    public void fallbackExtensionAndFilenameHelperHandleKnownAndUnknownMimes() {
        assertEquals(".wasm", DownloadBridgeProtocol.fallbackExtensionForMime("application/wasm"));
        assertEquals(".png", DownloadBridgeProtocol.fallbackExtensionForMime("image/png"));
        assertEquals("", DownloadBridgeProtocol.fallbackExtensionForMime("application/x-unknown"));
        assertEquals("export.csv", DownloadBridgeProtocol.ensureFilenameWithFallback("export", "text/csv", "download"));
        assertEquals("export.custom",
                DownloadBridgeProtocol.ensureFilenameWithFallback("export.custom", "text/csv", "download"));
    }
}
