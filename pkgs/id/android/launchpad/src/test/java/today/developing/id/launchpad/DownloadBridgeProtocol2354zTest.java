package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/**
 * Pure-JVM regression suite for {@link DownloadBridgeProtocol} covering oversize
 * {@code saveDataUrl} zero-allocation scanning, numeric boundary checks, same-origin
 * URL guards, Unicode code-point error truncation, and MIME extension fallbacks.
 */
public final class DownloadBridgeProtocol2354zTest {

    private static String repeatChar(char c, int count) {
        char[] chars = new char[count];
        java.util.Arrays.fill(chars, c);
        return new String(chars);
    }

    @Test
    public void parseRejectsNullEmptyAndMalformedMessages() {
        DownloadBridgeProtocol.BridgeMessage nullMsg = DownloadBridgeProtocol.parse(null);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, nullMsg.kind);
        assertEquals(0, nullMsg.id);

        DownloadBridgeProtocol.BridgeMessage emptyMsg = DownloadBridgeProtocol.parse("");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, emptyMsg.kind);
        assertEquals(0, emptyMsg.id);

        DownloadBridgeProtocol.BridgeMessage malformed = DownloadBridgeProtocol.parse("{not-json");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, malformed.kind);
        assertEquals(0, malformed.id);
    }

    @Test
    public void parseValidatesPositiveRequestIdAndKnownOp() {
        assertEquals(DownloadBridgeProtocol.Kind.INVALID,
                DownloadBridgeProtocol.parse("{\"id\":0,\"op\":\"finish\"}").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID,
                DownloadBridgeProtocol.parse("{\"id\":-3,\"op\":\"finish\"}").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID,
                DownloadBridgeProtocol.parse("{\"id\":\"5\",\"op\":\"finish\"}").kind);

        DownloadBridgeProtocol.BridgeMessage missingOp = DownloadBridgeProtocol.parse("{\"id\":11}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, missingOp.kind);
        assertEquals(11, missingOp.id);

        DownloadBridgeProtocol.BridgeMessage unknownOp =
                DownloadBridgeProtocol.parse("{\"id\":12,\"op\":\"deleteAll\"}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, unknownOp.kind);
        assertEquals(12, unknownOp.id);
    }

    @Test
    public void parseStartChecksTotalBytesBoundsAndAppliesFallbackExtension() {
        DownloadBridgeProtocol.BridgeMessage okZero = DownloadBridgeProtocol.parse(
                "{\"id\":1,\"op\":\"start\",\"name\":\"report\",\"mime\":\"application/pdf\",\"totalBytes\":0}");
        assertEquals(DownloadBridgeProtocol.Kind.START, okZero.kind);
        assertEquals("report.pdf", okZero.name);
        assertEquals("application/pdf", okZero.mime);
        assertEquals(0L, okZero.totalBytes);

        DownloadBridgeProtocol.BridgeMessage okMax = DownloadBridgeProtocol.parse(
                "{\"id\":2,\"op\":\"start\",\"name\":\"bundle.wasm\",\"mime\":\"application/wasm\",\"totalBytes\":"
                        + DownloadPolicy.MAX_STREAM_BYTES + "}");
        assertEquals(DownloadBridgeProtocol.Kind.START, okMax.kind);
        assertEquals("bundle.wasm", okMax.name);
        assertEquals((long) DownloadPolicy.MAX_STREAM_BYTES, okMax.totalBytes);

        DownloadBridgeProtocol.BridgeMessage negative = DownloadBridgeProtocol.parse(
                "{\"id\":3,\"op\":\"start\",\"name\":\"x\",\"totalBytes\":-1}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, negative.kind);
        assertEquals(3, negative.id);

        DownloadBridgeProtocol.BridgeMessage overLimit = DownloadBridgeProtocol.parse(
                "{\"id\":4,\"op\":\"start\",\"name\":\"x\",\"totalBytes\":"
                        + ((long) DownloadPolicy.MAX_STREAM_BYTES + 1L) + "}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, overLimit.kind);
        assertEquals(4, overLimit.id);

        DownloadBridgeProtocol.BridgeMessage nonNumeric = DownloadBridgeProtocol.parse(
                "{\"id\":5,\"op\":\"start\",\"name\":\"x\",\"totalBytes\":\"123\"}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, nonNumeric.kind);
        assertEquals(5, nonNumeric.id);
    }

    @Test
    public void parseChunkEnforcesNonEmptyAndMaxBase64Chars() {
        DownloadBridgeProtocol.BridgeMessage empty = DownloadBridgeProtocol.parse(
                "{\"id\":20,\"op\":\"chunk\",\"data\":\"\"}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, empty.kind);
        assertEquals(20, empty.id);

        String atLimit = repeatChar('A', DownloadPolicy.MAX_BRIDGE_CHUNK_BASE64_CHARS);
        DownloadBridgeProtocol.BridgeMessage ok = DownloadBridgeProtocol.parse(
                "{\"id\":21,\"op\":\"chunk\",\"data\":\"" + atLimit + "\"}");
        assertEquals(DownloadBridgeProtocol.Kind.CHUNK, ok.kind);
        assertEquals(DownloadPolicy.MAX_BRIDGE_CHUNK_BASE64_CHARS, ok.chunkBase64.length());

        String overLimit = repeatChar('A', DownloadPolicy.MAX_BRIDGE_CHUNK_BASE64_CHARS + 1);
        DownloadBridgeProtocol.BridgeMessage tooBig = DownloadBridgeProtocol.parse(
                "{\"id\":22,\"op\":\"chunk\",\"data\":\"" + overLimit + "\"}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, tooBig.kind);
        assertEquals(22, tooBig.id);
    }

    @Test
    public void parseOversizeSaveDataUrlScannerAcceptsCleanPayloadAndRejectsSmuggledKeys() {
        String largeBase64 = repeatChar('A', DownloadPolicy.MAX_BRIDGE_MESSAGE_CHARS + 1024);
        String clean = "{\"id\":31,\"op\":\"saveDataUrl\",\"name\":\"export.bin\","
                + "\"dataUrl\":\"data:application/octet-stream;base64," + largeBase64 + "\"}";
        DownloadBridgeProtocol.BridgeMessage accepted = DownloadBridgeProtocol.parse(clean);
        assertEquals(DownloadBridgeProtocol.Kind.SAVE_DATA_URL, accepted.kind);
        assertEquals(31, accepted.id);
        assertEquals("export.bin", accepted.name);
        assertNotNull(accepted.dataUrl);

        String duplicateOp = "{\"id\":32,\"op\":\"saveDataUrl\","
                + "\"dataUrl\":\"data:text/plain;base64," + largeBase64 + "\",\"op\":\"start\"}";
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(duplicateOp).kind);

        String escapedKey = "{\"id\":33,\"op\":\"saveDataUrl\","
                + "\"\\u006fp\":\"start\",\"dataUrl\":\"data:text/plain;base64," + largeBase64 + "\"}";
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(escapedKey).kind);

        String trailingGarbage = clean + " trailing";
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(trailingGarbage).kind);

        String oversizeNonDataUrl = "{\"id\":34,\"op\":\"finish\",\"pad\":\"" + largeBase64 + "\"}";
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(oversizeNonDataUrl).kind);
    }

    @Test
    public void parseSaveUrlEnforcesSameOriginHttpsAndSanitizesOptionalMetadata() {
        String allowedUrl = Catalog.ORIGIN + "/try/player/export.download";
        DownloadBridgeProtocol.BridgeMessage ok = DownloadBridgeProtocol.parse(
                "{\"id\":40,\"op\":\"saveUrl\",\"url\":\"" + allowedUrl
                        + "\",\"name\":\"../notes.txt\",\"mime\":\"text/plain; charset=utf-8\"}");
        assertEquals(DownloadBridgeProtocol.Kind.SAVE_URL, ok.kind);
        assertEquals(allowedUrl, ok.url);
        assertEquals("notes.txt", ok.name);
        assertEquals("text/plain", ok.mime);

        DownloadBridgeProtocol.BridgeMessage noOptional = DownloadBridgeProtocol.parse(
                "{\"id\":41,\"op\":\"saveUrl\",\"url\":\"" + allowedUrl + "\"}");
        assertEquals(DownloadBridgeProtocol.Kind.SAVE_URL, noOptional.kind);
        assertNull(noOptional.name);
        assertNull(noOptional.mime);

        DownloadBridgeProtocol.BridgeMessage crossOrigin = DownloadBridgeProtocol.parse(
                "{\"id\":42,\"op\":\"saveUrl\",\"url\":\"https://example.com/file.bin\"}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, crossOrigin.kind);
        assertEquals(42, crossOrigin.id);

        DownloadBridgeProtocol.BridgeMessage insecureHttp = DownloadBridgeProtocol.parse(
                "{\"id\":43,\"op\":\"saveUrl\",\"url\":\"http://id-launchpad.developing-today.workers.dev/a\"}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, insecureHttp.kind);
    }

    @Test
    public void parseErrorTruncatesAtCodePointBoundaryWithoutSplittingSurrogates() {
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < 210; i++) {
            sb.append("\uD83D\uDE00");
        }
        DownloadBridgeProtocol.BridgeMessage msg = DownloadBridgeProtocol.parse(
                "{\"id\":50,\"op\":\"error\",\"message\":\"" + sb.toString() + "\"}");
        assertEquals(DownloadBridgeProtocol.Kind.ERROR, msg.kind);
        assertEquals(200, msg.error.codePointCount(0, msg.error.length()));
        assertTrue(!Character.isHighSurrogate(msg.error.charAt(msg.error.length() - 1)));

        DownloadBridgeProtocol.BridgeMessage blank = DownloadBridgeProtocol.parse(
                "{\"id\":51,\"op\":\"error\",\"message\":\"   \"}");
        assertEquals(DownloadBridgeProtocol.Kind.ERROR, blank.kind);
        assertEquals("Download failed.", blank.error);
    }

    @Test
    public void fallbackExtensionAndEnsureFilenamePreserveExistingExtensions() {
        assertEquals(".json", DownloadBridgeProtocol.fallbackExtensionForMime("application/json"));
        assertEquals(".md", DownloadBridgeProtocol.fallbackExtensionForMime("text/markdown"));
        assertEquals(".webp", DownloadBridgeProtocol.fallbackExtensionForMime("image/webp"));
        assertEquals("", DownloadBridgeProtocol.fallbackExtensionForMime("application/octet-stream"));

        assertEquals("archive.zip",
                DownloadBridgeProtocol.ensureFilenameWithFallback("archive", "application/zip", "download"));
        assertEquals("custom.dat",
                DownloadBridgeProtocol.ensureFilenameWithFallback("custom.dat", "application/zip", "download"));
        assertEquals("download.txt",
                DownloadBridgeProtocol.ensureFilenameWithFallback("", "text/plain", "download"));
    }
}
