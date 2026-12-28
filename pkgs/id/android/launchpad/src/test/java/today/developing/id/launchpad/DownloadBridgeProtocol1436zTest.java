package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

/** Pure-JVM JUnit 4 parser and limit-hardening tests for {@link DownloadBridgeProtocol} (Lane B 1436z). */
public final class DownloadBridgeProtocol1436zTest {

    @Test
    public void parsesValidStartChunkFinishAbortErrorAndDataUrlMessages() {
        DownloadBridgeProtocol.BridgeMessage start = DownloadBridgeProtocol.parse(
                "{\"id\":7,\"op\":\"start\",\"name\":\"notes\",\"mime\":\"text/markdown\",\"totalBytes\":512}");
        assertEquals(DownloadBridgeProtocol.Kind.START, start.kind);
        assertEquals(7, start.id);
        assertEquals("notes.md", start.name);
        assertEquals("text/markdown", start.mime);
        assertEquals(512L, start.totalBytes);

        DownloadBridgeProtocol.BridgeMessage chunk = DownloadBridgeProtocol.parse(
                "{\"id\":7,\"op\":\"chunk\",\"data\":\"SGVsbG8=\"}");
        assertEquals(DownloadBridgeProtocol.Kind.CHUNK, chunk.kind);
        assertEquals("SGVsbG8=", chunk.chunkBase64);

        assertEquals(
                DownloadBridgeProtocol.Kind.FINISH,
                DownloadBridgeProtocol.parse("{\"id\":7,\"op\":\"finish\"}").kind);
        assertEquals(
                DownloadBridgeProtocol.Kind.ABORT,
                DownloadBridgeProtocol.parse("{\"id\":7,\"op\":\"abort\"}").kind);

        DownloadBridgeProtocol.BridgeMessage saveData = DownloadBridgeProtocol.parse(
                "{\"id\":9,\"op\":\"saveDataUrl\",\"name\":\"pic.png\",\"dataUrl\":\"data:image/png;base64,AA==\"}");
        assertEquals(DownloadBridgeProtocol.Kind.SAVE_DATA_URL, saveData.kind);
        assertEquals("pic.png", saveData.name);
        assertEquals("data:image/png;base64,AA==", saveData.dataUrl);

        DownloadBridgeProtocol.BridgeMessage err = DownloadBridgeProtocol.parse(
                "{\"id\":9,\"op\":\"error\",\"message\":\"disk\\r\\nfull\"}");
        assertEquals(DownloadBridgeProtocol.Kind.ERROR, err.kind);
        assertEquals("diskfull", err.error);
    }

    @Test
    public void rejectsMalformedMissingIdOversizeAndUnsupportedMessages() {
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(null).kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse("").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse("{not json").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse("{\"id\":0,\"op\":\"finish\"}").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse("{\"id\":1,\"op\":\"unknown\"}").kind);

        // totalBytes above 64 MiB limit must be rejected.
        long overLimit = (long) DownloadPolicy.MAX_STREAM_BYTES + 1L;
        DownloadBridgeProtocol.BridgeMessage tooBig = DownloadBridgeProtocol.parse(
                "{\"id\":3,\"op\":\"start\",\"name\":\"a.bin\",\"totalBytes\":" + overLimit + "}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, tooBig.kind);

        // Empty chunk or missing dataUrl must be rejected.
        assertEquals(
                DownloadBridgeProtocol.Kind.INVALID,
                DownloadBridgeProtocol.parse("{\"id\":4,\"op\":\"chunk\",\"data\":\"\"}").kind);
        assertEquals(
                DownloadBridgeProtocol.Kind.INVALID,
                DownloadBridgeProtocol.parse("{\"id\":5,\"op\":\"saveDataUrl\"}").kind);
    }

    @Test
    public void rejectsOversizeDuplicateOpSmugglingBeforeJsonDomAllocation() {
        StringBuilder pad = new StringBuilder(DownloadPolicy.MAX_BRIDGE_MESSAGE_CHARS + 64);
        pad.append("{\"id\":11,\"op\":\"saveDataUrl\",\"dataUrl\":\"data:text/plain;base64,");
        for (int i = 0; i < DownloadPolicy.MAX_BRIDGE_MESSAGE_CHARS; i++) {
            pad.append('A');
        }
        // Smuggled second "op" key at the end must be rejected by hasSingleSaveDataUrlOp.
        pad.append("\",\"op\":\"finish\"}");
        DownloadBridgeProtocol.BridgeMessage smuggled = DownloadBridgeProtocol.parse(pad.toString());
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, smuggled.kind);
        assertNull(smuggled.dataUrl);
    }

    @Test
    public void mapsMimeFallbackExtensionsAndPreservesExistingExtensions() {
        assertEquals(".pdf", DownloadBridgeProtocol.fallbackExtensionForMime("application/pdf"));
        assertEquals(".wasm", DownloadBridgeProtocol.fallbackExtensionForMime("APPLICATION/WASM; charset=binary"));
        assertEquals("", DownloadBridgeProtocol.fallbackExtensionForMime("application/x-unknown"));

        assertEquals("archive.zip", DownloadBridgeProtocol.ensureFilenameWithFallback("archive", "application/zip", "download"));
        assertEquals("archive.tar", DownloadBridgeProtocol.ensureFilenameWithFallback("archive.tar", "application/zip", "download"));
        assertTrue(DownloadBridgeProtocol.ensureFilenameWithFallback(null, "image/webp", "photo").endsWith(".webp"));
    }
}
