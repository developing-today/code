package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.*;

public class DownloadBridgeProtocol2344zTest {
    @Test
    public void parsesValidStartChunkFinishAbortAndErrorMessages() {
        DownloadBridgeProtocol.BridgeMessage start = DownloadBridgeProtocol.parse(
                "{\"id\":7,\"op\":\"start\",\"name\":\"report\",\"mime\":\"application/pdf\",\"totalBytes\":1024}");
        assertEquals(DownloadBridgeProtocol.Kind.START, start.kind);
        assertEquals(7, start.id);
        assertEquals("report.pdf", start.name);
        assertEquals("application/pdf", start.mime);
        assertEquals(1024L, start.totalBytes);

        DownloadBridgeProtocol.BridgeMessage chunk = DownloadBridgeProtocol.parse(
                "{\"id\":7,\"op\":\"chunk\",\"data\":\"SGVsbG8=\"}");
        assertEquals(DownloadBridgeProtocol.Kind.CHUNK, chunk.kind);
        assertEquals("SGVsbG8=", chunk.chunkBase64);

        assertEquals(DownloadBridgeProtocol.Kind.FINISH,
                DownloadBridgeProtocol.parse("{\"id\":7,\"op\":\"finish\"}").kind);
        assertEquals(DownloadBridgeProtocol.Kind.ABORT,
                DownloadBridgeProtocol.parse("{\"id\":7,\"op\":\"abort\"}").kind);

        DownloadBridgeProtocol.BridgeMessage err = DownloadBridgeProtocol.parse(
                "{\"id\":7,\"op\":\"error\",\"message\":\"Disk full\"}");
        assertEquals(DownloadBridgeProtocol.Kind.ERROR, err.kind);
        assertEquals("Disk full", err.error);

        DownloadBridgeProtocol.BridgeMessage blankErr = DownloadBridgeProtocol.parse(
                "{\"id\":7,\"op\":\"error\",\"message\":\"   \"}");
        assertEquals(DownloadBridgeProtocol.Kind.ERROR, blankErr.kind);
        assertEquals("Download failed.", blankErr.error);
    }

    @Test
    public void rejectsMalformedInvalidIdsUnsupportedOpsAndCrossOriginUrls() {
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(null).kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse("").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse("{not-json").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID,
                DownloadBridgeProtocol.parse("{\"id\":0,\"op\":\"finish\"}").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID,
                DownloadBridgeProtocol.parse("{\"id\":-5,\"op\":\"finish\"}").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID,
                DownloadBridgeProtocol.parse("{\"id\":1,\"op\":\"unknownOp\"}").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID,
                DownloadBridgeProtocol.parse("{\"id\":2,\"op\":\"chunk\",\"data\":\"\"}").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID,
                DownloadBridgeProtocol.parse("{\"id\":3,\"op\":\"saveUrl\",\"url\":\"https://evil.example/a.zip\"}").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID,
                DownloadBridgeProtocol.parse("{\"id\":4,\"op\":\"start\",\"totalBytes\":\"123\"}").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID,
                DownloadBridgeProtocol.parse(
                        "{\"id\":5,\"op\":\"start\",\"totalBytes\":" + (DownloadPolicy.MAX_STREAM_BYTES + 1L) + "}").kind);
    }

    @Test
    public void allowsOversizeSaveDataUrlOnlyWithSingleLeadingOp() {
        StringBuilder payload = new StringBuilder(DownloadPolicy.MAX_BRIDGE_MESSAGE_CHARS + 64);
        payload.append("{\"id\":9,\"op\":\"saveDataUrl\",\"name\":\"pic.png\",\"dataUrl\":\"data:image/png;base64,");
        for (int i = 0; i < DownloadPolicy.MAX_BRIDGE_MESSAGE_CHARS; i++) {
            payload.append('A');
        }
        payload.append("\"}");

        DownloadBridgeProtocol.BridgeMessage valid = DownloadBridgeProtocol.parse(payload.toString());
        assertEquals(DownloadBridgeProtocol.Kind.SAVE_DATA_URL, valid.kind);
        assertEquals(9, valid.id);
        assertEquals("pic.png", valid.name);

        // Duplicate top-level "op" key in oversize payload must be rejected before DOM parsing.
        String duplicateOp = payload.substring(0, payload.length() - 1) + ",\"op\":\"finish\"}";
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(duplicateOp).kind);
    }

    @Test
    public void appendsFallbackExtensionOnlyWhenFilenameLacksDot() {
        assertEquals(".json", DownloadBridgeProtocol.fallbackExtensionForMime("application/json"));
        assertEquals(".wasm", DownloadBridgeProtocol.fallbackExtensionForMime("application/wasm"));
        assertEquals("", DownloadBridgeProtocol.fallbackExtensionForMime("application/octet-stream"));
        assertEquals("notes.md",
                DownloadBridgeProtocol.ensureFilenameWithFallback("notes", "text/markdown", "download"));
        assertEquals("notes.txt",
                DownloadBridgeProtocol.ensureFilenameWithFallback("notes.txt", "text/markdown", "download"));
        assertEquals("archive",
                DownloadBridgeProtocol.ensureFilenameWithFallback("archive", "application/octet-stream", "download"));
    }
}
