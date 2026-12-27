package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/** Pure-JVM JUnit 4 tests for {@link DownloadBridgeProtocol} message parsing and MIME helpers. */
public final class DownloadBridgeProtocol1734zTest {

    @Test
    public void parseRejectsNullEmptyMalformedAndMissingOp() {
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(null).kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse("").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse("   ").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse("not-json").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse("{}").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse("{\"id\":1}").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID,
                DownloadBridgeProtocol.parse("{\"id\":1,\"op\":\"unknown\"}").kind);
    }

    @Test
    public void parseRejectsNonPositiveAndNonIntegerIds() {
        assertEquals(DownloadBridgeProtocol.Kind.INVALID,
                DownloadBridgeProtocol.parse("{\"id\":0,\"op\":\"finish\"}").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID,
                DownloadBridgeProtocol.parse("{\"id\":-3,\"op\":\"finish\"}").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID,
                DownloadBridgeProtocol.parse("{\"id\":\"1\",\"op\":\"finish\"}").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID,
                DownloadBridgeProtocol.parse("{\"op\":\"finish\"}").kind);
    }

    @Test
    public void parseStartNormalizesMimeAppliesFallbackExtensionAndAcceptsTotalBytes() {
        String raw = "{\"id\":7,\"op\":\"start\",\"name\":\"report\",\"mime\":\"application/json; charset=utf-8\",\"totalBytes\":1024}";
        DownloadBridgeProtocol.BridgeMessage msg = DownloadBridgeProtocol.parse(raw);

        assertEquals(DownloadBridgeProtocol.Kind.START, msg.kind);
        assertEquals(7, msg.id);
        assertEquals("application/json", msg.mime);
        assertEquals("report.json", msg.name);
        assertEquals(1024L, msg.totalBytes);
    }

    @Test
    public void parseStartRejectsNegativeOrOversizeTotalBytes() {
        String negative = "{\"id\":2,\"op\":\"start\",\"name\":\"a.bin\",\"totalBytes\":-1}";
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(negative).kind);

        long tooLarge = DownloadPolicy.MAX_STREAM_BYTES + 1L;
        String oversize = "{\"id\":3,\"op\":\"start\",\"name\":\"a.bin\",\"totalBytes\":" + tooLarge + "}";
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(oversize).kind);
    }

    @Test
    public void parseChunkFinishAbortAndErrorSanitization() {
        DownloadBridgeProtocol.BridgeMessage chunk = DownloadBridgeProtocol.parse(
                "{\"id\":4,\"op\":\"chunk\",\"data\":\"SGVsbG8=\"}");
        assertEquals(DownloadBridgeProtocol.Kind.CHUNK, chunk.kind);
        assertEquals(4, chunk.id);
        assertEquals("SGVsbG8=", chunk.chunkBase64);

        assertEquals(DownloadBridgeProtocol.Kind.INVALID,
                DownloadBridgeProtocol.parse("{\"id\":4,\"op\":\"chunk\",\"data\":\"\"}").kind);

        DownloadBridgeProtocol.BridgeMessage finish = DownloadBridgeProtocol.parse(
                "{\"id\":4,\"op\":\"finish\"}");
        assertEquals(DownloadBridgeProtocol.Kind.FINISH, finish.kind);
        assertEquals(4, finish.id);

        DownloadBridgeProtocol.BridgeMessage abort = DownloadBridgeProtocol.parse(
                "{\"id\":4,\"op\":\"abort\"}");
        assertEquals(DownloadBridgeProtocol.Kind.ABORT, abort.kind);
        assertEquals(4, abort.id);

        DownloadBridgeProtocol.BridgeMessage emptyErr = DownloadBridgeProtocol.parse(
                "{\"id\":5,\"op\":\"error\",\"message\":\"   \"}");
        assertEquals(DownloadBridgeProtocol.Kind.ERROR, emptyErr.kind);
        assertEquals("Download failed.", emptyErr.error);

        StringBuilder longMsg = new StringBuilder();
        for (int i = 0; i < 250; i++) {
            longMsg.append('e');
        }
        DownloadBridgeProtocol.BridgeMessage cappedErr = DownloadBridgeProtocol.parse(
                "{\"id\":6,\"op\":\"error\",\"message\":\"" + longMsg + "\"}");
        assertEquals(DownloadBridgeProtocol.Kind.ERROR, cappedErr.kind);
        assertNotNull(cappedErr.error);
        assertTrue(cappedErr.error.codePointCount(0, cappedErr.error.length()) <= 200);
    }

    @Test
    public void parseSaveUrlEnforcesSameOriginHttpsPolicy() {
        String validUrl = Catalog.ORIGIN + "/try/pages/export.download";
        DownloadBridgeProtocol.BridgeMessage ok = DownloadBridgeProtocol.parse(
                "{\"id\":8,\"op\":\"saveUrl\",\"url\":\"" + validUrl + "\",\"name\":\"export.download\"}");
        assertEquals(DownloadBridgeProtocol.Kind.SAVE_URL, ok.kind);
        assertEquals(validUrl, ok.url);
        assertEquals("export.download", ok.name);

        DownloadBridgeProtocol.BridgeMessage crossOrigin = DownloadBridgeProtocol.parse(
                "{\"id\":9,\"op\":\"saveUrl\",\"url\":\"https://evil.example/file.bin\"}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, crossOrigin.kind);

        DownloadBridgeProtocol.BridgeMessage httpScheme = DownloadBridgeProtocol.parse(
                "{\"id\":10,\"op\":\"saveUrl\",\"url\":\"http://id-launchpad.developing-today.workers.dev/try/pages/a\"}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, httpScheme.kind);
    }

    @Test
    public void parseSaveDataUrlAcceptsValidPayloadAndRejectsMissingDataUrl() {
        DownloadBridgeProtocol.BridgeMessage ok = DownloadBridgeProtocol.parse(
                "{\"id\":11,\"op\":\"saveDataUrl\",\"name\":\"note.txt\",\"dataUrl\":\"data:text/plain;base64,SGVsbG8=\"}");
        assertEquals(DownloadBridgeProtocol.Kind.SAVE_DATA_URL, ok.kind);
        assertEquals(11, ok.id);
        assertEquals("note.txt", ok.name);
        assertEquals("data:text/plain;base64,SGVsbG8=", ok.dataUrl);

        DownloadBridgeProtocol.BridgeMessage missing = DownloadBridgeProtocol.parse(
                "{\"id\":12,\"op\":\"saveDataUrl\",\"name\":\"note.txt\"}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, missing.kind);
        assertNull(missing.dataUrl);
    }

    @Test
    public void fallbackExtensionAndEnsureFilenameWithFallback() {
        assertEquals(".json", DownloadBridgeProtocol.fallbackExtensionForMime("application/json"));
        assertEquals(".wasm", DownloadBridgeProtocol.fallbackExtensionForMime("application/wasm"));
        assertEquals(".png", DownloadBridgeProtocol.fallbackExtensionForMime("image/png"));
        assertEquals("", DownloadBridgeProtocol.fallbackExtensionForMime("application/x-custom-unknown"));

        assertEquals("archive.json",
                DownloadBridgeProtocol.ensureFilenameWithFallback("archive", "application/json", "download"));
        assertEquals("archive.txt",
                DownloadBridgeProtocol.ensureFilenameWithFallback("archive.txt", "application/json", "download"));
    }
}
