package today.developing.id.launchpad;

import org.junit.Test;

import java.nio.charset.StandardCharsets;
import java.util.Base64;

import static org.junit.Assert.*;

public final class DownloadPolicyTest {
    private static final String BASE = Catalog.ORIGIN + "/try/store/";

    @Test public void sanitizeFilenameStripsTraversalBidiControlsAndPreservesExtension() {
        // Oracle: untrusted filenames never contain path separators, .., control/BiDi chars, or exceed 120 chars.
        assertEquals("report.pdf", DownloadPolicy.sanitizeFilename("../../etc/report.pdf", "fallback.bin"));
        assertEquals("secret.txt", DownloadPolicy.sanitizeFilename("..\\..\\windows\\secret.txt", "fallback.bin"));
        assertEquals("a.b.txt", DownloadPolicy.sanitizeFilename("a..b.txt", "fallback.bin"));
        assertEquals("fdp.invoice.pdf", DownloadPolicy.sanitizeFilename("\u202Efdp.invoice\u202C\r\n.pdf", "fallback.bin"));
        assertEquals("name.txt", DownloadPolicy.sanitizeFilename("\u200E\u200F\u2066  ...name.txt...  \u2069", "fallback.bin"));
        assertEquals("name.txt", DownloadPolicy.sanitizeFilename("..name..txt..", "fallback.bin"));
        assertEquals("clean name.json", DownloadPolicy.sanitizeFilename("clean\t\n   name.json", "fallback.bin"));
        assertEquals("download.bin", DownloadPolicy.sanitizeFilename("///...///", "download.bin"));
        assertEquals("download", DownloadPolicy.sanitizeFilename(null, null));
        assertEquals("my file.txt", DownloadPolicy.sanitizeFilename("my:*?\"<>| file.txt", "fallback.bin"));

        String longName = "a".repeat(200) + ".wasm";
        String capped = DownloadPolicy.sanitizeFilename(longName, "fallback.bin");
        assertEquals(DownloadPolicy.MAX_FILENAME_LENGTH, capped.length());
        assertTrue(capped.endsWith(".wasm"));

        String longNoExt = "b".repeat(200);
        assertEquals(DownloadPolicy.MAX_FILENAME_LENGTH,
                DownloadPolicy.sanitizeFilename(longNoExt, "fallback.bin").length());

        String cleaned = DownloadPolicy.sanitizeFilename("a....b/c/..evil\u202E\u0000name.html", "x.html");
        assertFalse(cleaned.contains("/"));
        assertFalse(cleaned.contains("\\"));
        assertFalse(cleaned.contains(".."));
        assertFalse(cleaned.contains("\u202E"));
        assertFalse(cleaned.contains("\0"));

        String invisible = "a\u00ADb\u034Fc\u180Ed\u200Be\u200Cf\u200Dg\u2060h\u2061i\u2064j\u3164k\uFFA0l\uFEFFm.txt";
        assertEquals("abcdefghijklm.txt", DownloadPolicy.sanitizeFilename(invisible, "fallback.bin"));
    }

    @Test public void sanitizeHeaderValueStripsCrLfAndControls() {
        assertEquals("IDLaunchpad/1.0X-Injected: bad Test",
                DownloadPolicy.sanitizeHeaderValue("IDLaunchpad/1.0\r\nX-Injected: bad\0 Test\t\u2028\u2029"));
        assertEquals("", DownloadPolicy.sanitizeHeaderValue(null));
        assertEquals(DownloadPolicy.MAX_HEADER_LENGTH,
                DownloadPolicy.sanitizeHeaderValue("x".repeat(2000)).length());
    }

    @Test public void sanitizeFilenameCapsCodePointsUtf8BytesAndPrefixesWindowsReserved() {
        // Surrogate-pair emoji (4 UTF-8 bytes, 2 chars, 1 code point each): must never split a pair.
        String emojiLong = "\uD83D\uDE80".repeat(100) + ".bin";
        String emojiCapped = DownloadPolicy.sanitizeFilename(emojiLong, "fallback.bin");
        assertTrue(emojiCapped.endsWith(".bin"));
        assertTrue(emojiCapped.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);
        assertTrue(emojiCapped.codePointCount(0, emojiCapped.length()) <= DownloadPolicy.MAX_FILENAME_LENGTH);
        for (int i = 0; i < emojiCapped.length(); i++) {
            char c = emojiCapped.charAt(i);
            if (Character.isHighSurrogate(c)) {
                assertTrue("Unpaired high surrogate at " + i,
                        i + 1 < emojiCapped.length() && Character.isLowSurrogate(emojiCapped.charAt(i + 1)));
                i++;
            } else {
                assertFalse("Unpaired low surrogate at " + i, Character.isLowSurrogate(c));
            }
        }

        // CJK chars (3 UTF-8 bytes each): 100 chars = 300 bytes -> capped <= 255 bytes with extension preserved.
        String cjkLong = "\u4E2D".repeat(100) + ".txt";
        String cjkCapped = DownloadPolicy.sanitizeFilename(cjkLong, "fallback.txt");
        assertTrue(cjkCapped.endsWith(".txt"));
        assertTrue("Expected <= 255 UTF-8 bytes, got " + cjkCapped.getBytes(StandardCharsets.UTF_8).length,
                cjkCapped.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);
        assertEquals(83 + 4, cjkCapped.codePointCount(0, cjkCapped.length()));

        // Windows reserved basenames (bare or with extension, case-insensitive).
        assertEquals("_CON", DownloadPolicy.sanitizeFilename("CON", "fallback.bin"));
        assertEquals("_con", DownloadPolicy.sanitizeFilename("con", "fallback.bin"));
        assertEquals("_NUL.txt", DownloadPolicy.sanitizeFilename("NUL.txt", "fallback.bin"));
        assertEquals("_prn.json", DownloadPolicy.sanitizeFilename("prn.json", "fallback.bin"));
        assertEquals("_aux", DownloadPolicy.sanitizeFilename("aux", "fallback.bin"));
        assertEquals("_COM1.tar.gz", DownloadPolicy.sanitizeFilename("COM1.tar.gz", "fallback.bin"));
        assertEquals("_lpt9.bin", DownloadPolicy.sanitizeFilename("lpt9.bin", "fallback.bin"));
        assertEquals("CONSOLE.txt", DownloadPolicy.sanitizeFilename("CONSOLE.txt", "fallback.bin"));
    }

    @Test public void sanitizeMimeTypeRejectsInvalidOrParameters() {
        assertEquals("application/json", DownloadPolicy.sanitizeMimeType("Application/JSON; charset=utf-8"));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType("not a mime"));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType("text/html\r\nX-Evil: 1"));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType(null));
    }

    @Test public void allowedHttpDownloadAndRedirectsEnforceSameOriginHttps() {
        // Oracle: only exact same-origin HTTPS URLs without userinfo/control chars may download or redirect.
        String ok = Catalog.ORIGIN + "/try/flight.download";
        assertTrue(DownloadPolicy.isAllowedHttpDownload(ok));
        assertFalse(DownloadPolicy.isAllowedHttpDownload("http://id-launchpad.developing-today.workers.dev/try/flight.download"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload("https://evil.example/try/flight.download"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload("https://user@" + Catalog.ORIGIN.substring(8) + "/try/flight.download"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload(Catalog.ORIGIN + ":8443/try/flight.download"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload(Catalog.ORIGIN + "/try/flight.download\r\n"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload(Catalog.STORE + "?android=" + "a".repeat(64)));
        assertFalse(DownloadPolicy.isAllowedHttpDownload(Catalog.STORE + "?android=short"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload(Catalog.STORE + "?%61ndroid=123"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload(Catalog.ORIGIN + "/try/store?pair=1"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload(Catalog.ORIGIN + "/try/store/index.html?native-google=1"));
        String[] nonCanonicalAuthUrls = {
                Catalog.ORIGIN + "/try/store//?android=123",
                Catalog.ORIGIN + "/try/store/./?pair=1",
                Catalog.ORIGIN + "/try/store/%69ndex.html?native-google=1",
                Catalog.ORIGIN + "/try/store/../store/?android=123",
                Catalog.ORIGIN + "/try/STORE/?android=123",
                Catalog.ORIGIN + "/try/store;x=1?android=123",
                Catalog.ORIGIN + "/try/store/auth?pair=1",
                Catalog.ORIGIN + "/try/pages/?android=123",
                Catalog.ORIGIN + "/try/store/?x=1;pair=1",
                Catalog.ORIGIN + "/try/store/?%20ANDROID=123",
                Catalog.ORIGIN + "/try/store/?+pair=1"
        };
        for (String authUrl : nonCanonicalAuthUrls) {
            assertTrue("Expected hasStoreAuthParam true for " + authUrl, HostedLinks.hasStoreAuthParam(authUrl));
            assertFalse("Expected isAllowedHttpDownload false for " + authUrl,
                    DownloadPolicy.isAllowedHttpDownload(authUrl));
        }
        assertFalse(DownloadPolicy.isAllowedHttpDownload(Catalog.STORE + "?approve-link=" + "b".repeat(64)));
        assertFalse(DownloadPolicy.isAllowedHttpDownload(Catalog.ORIGIN + "/try/pages/?%61pprove-link=1"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload("blob:https://example.com/123"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload("javascript:alert(1)"));
        assertFalse(DownloadPolicy.isAllowedHttpDownload(null));

        assertEquals(Catalog.ORIGIN + "/try/files/next.wasm",
                DownloadPolicy.resolveSameOriginRedirect(ok, "/try/files/next.wasm"));
        assertEquals(Catalog.ORIGIN + "/try/next.wasm",
                DownloadPolicy.resolveSameOriginRedirect(ok, "next.wasm"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(ok, "https://evil.example/next.wasm"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(ok, "//evil.example/next.wasm"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(ok, "http://id-launchpad.developing-today.workers.dev/try/next.wasm"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(ok, "/try/next.wasm\r\nX-Bad: 1"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect("https://evil.example/a", "/b"));
        assertNull(DownloadPolicy.resolveSameOriginRedirect(ok, null));
    }

    @Test public void isDownloadPathMatchesBareQueryAndFragmentOnly() {
        assertTrue(DownloadPolicy.isDownloadPath(Catalog.ORIGIN + "/try/flight.download"));
        assertTrue(DownloadPolicy.isDownloadPath(Catalog.ORIGIN + "/try/flight.download?v=2&ts=9"));
        assertTrue(DownloadPolicy.isDownloadPath(Catalog.ORIGIN + "/try/FLIGHT.DOWNLOAD?v=1"));
        assertTrue(DownloadPolicy.isDownloadPath(Catalog.ORIGIN + "/try/flight.download#part"));
        assertFalse(DownloadPolicy.isDownloadPath(BASE + "?file=flight.download"));
        assertFalse(DownloadPolicy.isDownloadPath(Catalog.ORIGIN + "/try/flight.download.html"));
        assertFalse(DownloadPolicy.isDownloadPath("https://evil.example/try/flight.download"));
        assertFalse(DownloadPolicy.isDownloadPath(null));
    }

    @Test public void parseDataUrlHandlesBase64PercentEncodedAndEnforcesBounds() {
        byte[] raw = "Hello, world!+50%".getBytes(StandardCharsets.UTF_8);
        String b64Url = "data:text/plain;charset=utf-8;base64,"
                + Base64.getEncoder().encodeToString(raw);
        DownloadPolicy.ParsedDataUrl parsedB64 = DownloadPolicy.parseDataUrl(b64Url, 1024);
        assertNotNull(parsedB64);
        assertEquals("text/plain", parsedB64.mime);
        assertArrayEquals(raw, parsedB64.bytes);

        String pctUrl = "data:application/json,{\"ok\":true,\"plus\":\"a+b%21\"}";
        DownloadPolicy.ParsedDataUrl parsedPct = DownloadPolicy.parseDataUrl(pctUrl, 1024);
        assertNotNull(parsedPct);
        assertEquals("application/json", parsedPct.mime);
        assertEquals("{\"ok\":true,\"plus\":\"a+b!\"}", new String(parsedPct.bytes, StandardCharsets.UTF_8));

        DownloadPolicy.ParsedDataUrl parsedEmoji = DownloadPolicy.parseDataUrl("data:text/plain,hi \uD83D\uDE80!", 1024);
        assertNotNull(parsedEmoji);
        assertEquals("hi \uD83D\uDE80!", new String(parsedEmoji.bytes, StandardCharsets.UTF_8));

        assertNull(DownloadPolicy.parseDataUrl(b64Url, 4));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain,abcdef", 3));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain,%ZZ", 100));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain;base64,!!!invalid!!!", 100));
        assertNull(DownloadPolicy.parseDataUrl("https://example.org/file", 100));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain;base64,AA==", DownloadPolicy.MAX_SINGLE_SHOT_BYTES + 1));
    }

    @Test public void byteLimitChecksDeclaredAndStreamedSizes() {
        assertTrue(DownloadPolicy.isWithinByteLimit(-1L, 0L, DownloadPolicy.MAX_STREAM_BYTES));
        assertTrue(DownloadPolicy.isWithinByteLimit(100L, 100L, DownloadPolicy.MAX_STREAM_BYTES));
        assertFalse(DownloadPolicy.isWithinByteLimit(DownloadPolicy.MAX_STREAM_BYTES + 1L, 0L, DownloadPolicy.MAX_STREAM_BYTES));
        assertFalse(DownloadPolicy.isWithinByteLimit(-1L, DownloadPolicy.MAX_STREAM_BYTES + 1L, DownloadPolicy.MAX_STREAM_BYTES));
        assertFalse(DownloadPolicy.isWithinByteLimit(10L, -1L, 100L));
    }

    @Test public void bridgeProtocolValidatesMessagesAndRejectsMaliciousInputs() {
        DownloadBridgeProtocol.BridgeMessage start = DownloadBridgeProtocol.parse(
                "{\"op\":\"start\",\"id\":1,\"name\":\"../save\",\"mime\":\"application/json\",\"totalBytes\":128}");
        assertEquals(DownloadBridgeProtocol.Kind.START, start.kind);
        assertEquals(1, start.id);
        assertEquals("save.json", start.name);
        assertEquals("application/json", start.mime);
        assertEquals(128L, start.totalBytes);

        DownloadBridgeProtocol.BridgeMessage tooBig = DownloadBridgeProtocol.parse(
                "{\"op\":\"start\",\"id\":2,\"name\":\"huge.bin\",\"totalBytes\":"
                        + (DownloadPolicy.MAX_STREAM_BYTES + 1L) + "}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, tooBig.kind);

        DownloadBridgeProtocol.BridgeMessage chunk = DownloadBridgeProtocol.parse(
                "{\"op\":\"chunk\",\"id\":1,\"data\":\"SGVsbG8=\"}");
        assertEquals(DownloadBridgeProtocol.Kind.CHUNK, chunk.kind);
        assertEquals("SGVsbG8=", chunk.chunkBase64);

        DownloadBridgeProtocol.BridgeMessage finish = DownloadBridgeProtocol.parse("{\"op\":\"finish\",\"id\":1}");
        assertEquals(DownloadBridgeProtocol.Kind.FINISH, finish.kind);

        DownloadBridgeProtocol.BridgeMessage abort = DownloadBridgeProtocol.parse("{\"op\":\"abort\",\"id\":1}");
        assertEquals(DownloadBridgeProtocol.Kind.ABORT, abort.kind);

        DownloadBridgeProtocol.BridgeMessage saveUrl = DownloadBridgeProtocol.parse(
                "{\"op\":\"saveUrl\",\"id\":3,\"url\":\"" + Catalog.ORIGIN + "/try/flight.download\","
                        + "\"name\":\"report.json\",\"mime\":\"application/json; charset=utf-8\"}");
        assertEquals(DownloadBridgeProtocol.Kind.SAVE_URL, saveUrl.kind);
        assertEquals("report.json", saveUrl.name);
        assertEquals("application/json", saveUrl.mime);

        DownloadBridgeProtocol.BridgeMessage offOrigin = DownloadBridgeProtocol.parse(
                "{\"op\":\"saveUrl\",\"id\":4,\"url\":\"https://evil.example/try/flight.download\"}");
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, offOrigin.kind);

        DownloadBridgeProtocol.BridgeMessage dataUrl = DownloadBridgeProtocol.parse(
                "{\"op\":\"saveDataUrl\",\"id\":5,\"name\":\"notes\",\"dataUrl\":\"data:text/plain,hi\"}");
        assertEquals(DownloadBridgeProtocol.Kind.SAVE_DATA_URL, dataUrl.kind);

        assertEquals(DownloadBridgeProtocol.Kind.INVALID,
                DownloadBridgeProtocol.parse("not json").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID,
                DownloadBridgeProtocol.parse("{\"op\":\"finish\",\"id\":0}").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID,
                DownloadBridgeProtocol.parse("{\"op\":\"finish\",\"id\":true}").kind);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID,
                DownloadBridgeProtocol.parse("{\"op\":\"exec\",\"id\":6}").kind);

        // Spoofed "saveDataUrl" substring inside an oversize non-saveDataUrl message must be rejected.
        String spoofStart = "{\"op\":\"start\",\"id\":7,\"name\":\"\\\"saveDataUrl\\\"\",\"pad\":\""
                + "x".repeat(DownloadPolicy.MAX_BRIDGE_MESSAGE_CHARS + 100) + "\"}";
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(spoofStart).kind);

        // Duplicate op trick with leading saveDataUrl and trailing start over limit must also be rejected.
        String dupOp = "{\"op\":\"saveDataUrl\",\"id\":8,\"op\":\"start\",\"pad\":\""
                + "x".repeat(DownloadPolicy.MAX_BRIDGE_MESSAGE_CHARS + 100) + "\"}";
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(dupOp).kind);

        // Trailing duplicate op, escaped key, and semicolon separator over limit must be rejected pre-DOM.
        String pad = "a".repeat(DownloadPolicy.MAX_BRIDGE_MESSAGE_CHARS + 100);
        String trailingDupOp = "{\"op\":\"saveDataUrl\",\"id\":11,\"dataUrl\":\"data:text/plain," + pad + "\",\"op\":\"start\"}";
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(trailingDupOp).kind);
        String escapedKey = "{\"op\":\"saveDataUrl\",\"id\":12,\"dataUrl\":\"data:text/plain," + pad + "\",\"\\u006fp\":\"start\"}";
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(escapedKey).kind);
        String semiSep = "{\"op\":\"saveDataUrl\";\"id\":13;\"dataUrl\":\"data:text/plain," + pad + "\"}";
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, DownloadBridgeProtocol.parse(semiSep).kind);
        // Comment and single-quote tokens with paired unescaped quotes and no duplicate op key must be
        // rejected pre-DOM by the comment/single-quote guard (not by quote imbalance or duplicate op).
        String blockCommentDesync = "{\"op\":\"saveDataUrl\",\"id\":14,\"x\":/* \" */\"a\"/* \" */,\"dataUrl\":\"data:text/plain," + pad + "\"}";
        DownloadBridgeProtocol.BridgeMessage blockRes = DownloadBridgeProtocol.parse(blockCommentDesync);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, blockRes.kind);
        assertEquals(0, blockRes.id);
        assertEquals("Download message exceeds size limit.", blockRes.error);
        String lineCommentDesync = "{\"op\":\"saveDataUrl\",\"id\":15,\"x\":// \"\n\"a\"// \"\n,\"dataUrl\":\"data:text/plain," + pad + "\"}";
        DownloadBridgeProtocol.BridgeMessage lineRes = DownloadBridgeProtocol.parse(lineCommentDesync);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, lineRes.kind);
        assertEquals(0, lineRes.id);
        assertEquals("Download message exceeds size limit.", lineRes.error);
        String hashCommentDesync = "{\"op\":\"saveDataUrl\",\"id\":16,\"x\":# \"\n\"a\"# \"\n,\"dataUrl\":\"data:text/plain," + pad + "\"}";
        DownloadBridgeProtocol.BridgeMessage hashRes = DownloadBridgeProtocol.parse(hashCommentDesync);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, hashRes.kind);
        assertEquals(0, hashRes.id);
        assertEquals("Download message exceeds size limit.", hashRes.error);
        String singleQuoteDesync = "{\"op\":\"saveDataUrl\",\"id\":17,\"x\":['a\"b','c\"d'],\"dataUrl\":\"data:text/plain," + pad + "\"}";
        DownloadBridgeProtocol.BridgeMessage quoteRes = DownloadBridgeProtocol.parse(singleQuoteDesync);
        assertEquals(DownloadBridgeProtocol.Kind.INVALID, quoteRes.kind);
        assertEquals(0, quoteRes.id);
        assertEquals("Download message exceeds size limit.", quoteRes.error);

        // Valid oversize saveDataUrl with leading header still parses.
        String bigDataUrl = "{\"op\":\"saveDataUrl\",\"id\":9,\"name\":\"big.txt\",\"dataUrl\":\"data:text/plain,"
                + "a".repeat(DownloadPolicy.MAX_BRIDGE_MESSAGE_CHARS + 100) + "\"}";
        DownloadBridgeProtocol.BridgeMessage parsedBig = DownloadBridgeProtocol.parse(bigDataUrl);
        assertEquals(DownloadBridgeProtocol.Kind.SAVE_DATA_URL, parsedBig.kind);
        assertEquals(9, parsedBig.id);

        // Error op parses and sanitizes message.
        DownloadBridgeProtocol.BridgeMessage errMsg = DownloadBridgeProtocol.parse(
                "{\"op\":\"error\",\"id\":10,\"message\":\"Fetch\\r\\nfailed\\u2028" + "!".repeat(250) + "\"}");
        assertEquals(DownloadBridgeProtocol.Kind.ERROR, errMsg.kind);
        assertEquals(10, errMsg.id);
        assertFalse(errMsg.error.contains("\r"));
        assertFalse(errMsg.error.contains("\u2028"));
        assertEquals(200, errMsg.error.codePointCount(0, errMsg.error.length()));
    }
}
