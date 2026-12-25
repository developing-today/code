package today.developing.id.launchpad;

import org.junit.Test;

import java.io.ByteArrayInputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.nio.file.Files;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeSet;

import static org.junit.Assert.*;

public final class OfflineBundleRefresh2223zTest {
    private static byte[] wasm(int... payload) {
        byte[] bytes = new byte[8 + payload.length];
        byte[] header = {0, 0x61, 0x73, 0x6d, 1, 0, 0, 0};
        System.arraycopy(header, 0, bytes, 0, header.length);
        for (int i = 0; i < payload.length; i++) {
            bytes[8 + i] = (byte) payload[i];
        }
        return bytes;
    }

    private static String digest(byte[] bytes) {
        return OfflineBundleDiff.sha256Hex(bytes);
    }

    private static String repeat(String value, int count) {
        StringBuilder sb = new StringBuilder(value.length() * count);
        for (int i = 0; i < count; i++) {
            sb.append(value);
        }
        return sb.toString();
    }

    @Test public void duplicateKeysInsideObjectFollowStrictConflictAndIdempotenceRules() {
        String h1 = digest(wasm(1));
        String h2 = digest(wasm(2));
        String catalog = "["
                + "{\"id\":\"same-id\",\"id\":\"same-id\",\"wasmSha256\":\"" + h1 + "\",\"wasmSha256\":\"" + h1 + "\"},"
                + "{\"id\":\"diff-id-a\",\"id\":\"diff-id-b\",\"wasmSha256\":\"" + h1 + "\"},"
                + "{\"id\":\"same-sha\",\"sha256\":\"" + h2 + "\",\"sha256\":\"" + h2 + "\"},"
                + "{\"id\":\"diff-sha\",\"sha256\":\"" + h1 + "\",\"sha256\":\"" + h2 + "\"},"
                + "{\"id\":\"conflict-wasm-no-fallback\",\"wasmSha256\":\"" + h1 + "\",\"wasmSha256\":\"" + h2 + "\",\"sha256\":\"" + h1 + "\"},"
                + "{}"
                + "]";

        Map<String, String> parsed = OfflineBundleRefresh.parseCatalogDigests(catalog);
        assertEquals(2, parsed.size());
        assertEquals(h1, parsed.get("same-id"));
        assertEquals(h2, parsed.get("same-sha"));
        assertFalse(parsed.containsKey("diff-id-a"));
        assertFalse(parsed.containsKey("diff-id-b"));
        assertFalse(parsed.containsKey("diff-sha"));
        assertFalse(parsed.containsKey("conflict-wasm-no-fallback"));
    }

    @Test public void poisonedIdCannotBeReaddedByThirdCatalogEntry() {
        String h1 = digest(wasm(10));
        String h2 = digest(wasm(20));
        String catalog = "["
                + "{\"id\":\"flip-flop\",\"wasmSha256\":\"" + h1 + "\"},"
                + "{\"id\":\"flip-flop\",\"wasmSha256\":\"" + h2 + "\"},"
                + "{\"id\":\"flip-flop\",\"wasmSha256\":\"" + h1 + "\"},"
                + "{\"id\":\"clean-app\",\"wasmSha256\":\"" + h2 + "\"}"
                + "]";

        Map<String, String> parsed = OfflineBundleRefresh.parseCatalogDigests(catalog);
        assertEquals(Collections.singletonMap("clean-app", h2), parsed);
    }

    @Test public void jsonParserHandlesNumbersUnicodeHexCaseAndExactDepthBoundary() {
        String h1 = digest(wasm(30));
        String nested64 = repeat("[", 64) + repeat("]", 64);
        String nested65 = repeat("[", 65) + repeat("]", 65);

        String okJson = "[{\"\u0069d\":\"num-\u0061pp\",\"a\":-0,\"b\":0e0,\"c\":1.0E+0,\"d\":1e-0,"
                + "\"deep\":" + nested64 + ",\"wasmSha256\":\"" + h1 + "\"}]";
        Map<String, String> parsed = OfflineBundleRefresh.parseCatalogDigests(okJson);
        assertEquals(Collections.singletonMap("num-app", h1), parsed);

        String tooDeepJson = "[{\"id\":\"num-app\",\"deep\":" + nested65 + ",\"wasmSha256\":\"" + h1 + "\"}]";
        assertTrue(OfflineBundleRefresh.parseCatalogDigests(tooDeepJson).isEmpty());
    }

    @Test public void filterInstalledDigestsRejectsNullAndUppercaseDigests() {
        String h1 = digest(wasm(40));
        Map<String, String> remote = new LinkedHashMap<String, String>();
        remote.put("valid-app", h1);
        remote.put("upper-app", h1.toUpperCase());
        remote.put("null-app", null);
        remote.put("short-app", "deadbeef");

        Set<String> all = new TreeSet<String>(Arrays.asList("valid-app", "upper-app", "null-app", "short-app"));
        Map<String, String> filtered = OfflineBundleRefresh.filterInstalledDigests(remote, all, all);
        assertEquals(Collections.singletonMap("valid-app", h1), filtered);
    }

    @Test public void refreshInstalledRetainsPriorModuleOnIoAndRuntimeFetcherFailures() throws Exception {
        File files = Files.createTempDirectory("offline-refresh-2223z").toFile();
        OfflineBundleStore store = new OfflineBundleStore(files);

        byte[] ioOld = wasm(1, 2);
        byte[] rtOld = wasm(3, 4);
        store.installWithDigest("io-fail", new ByteArrayInputStream(ioOld), digest(ioOld));
        store.installWithDigest("rt-fail", new ByteArrayInputStream(rtOld), digest(rtOld));

        Map<String, String> remote = new LinkedHashMap<String, String>();
        remote.put("io-fail", digest(wasm(1, 2, 9)));
        remote.put("rt-fail", digest(wasm(3, 4, 9)));
        Set<String> allowed = new TreeSet<String>(Arrays.asList("io-fail", "rt-fail"));

        List<OfflineBundleDiff.RefreshOutcome> outcomes = OfflineBundleRefresh.refreshInstalled(
                store, remote, allowed, new OfflineBundleStore.ModuleFetcher() {
                    @Override public InputStream open(String id) throws IOException {
                        if ("io-fail".equals(id)) throw new IOException("network timeout");
                        throw new IllegalStateException("unexpected stream reset");
                    }
                });

        Map<String, OfflineBundleDiff.RefreshOutcome> byId = new HashMap<String, OfflineBundleDiff.RefreshOutcome>();
        for (OfflineBundleDiff.RefreshOutcome outcome : outcomes) {
            byId.put(outcome.id, outcome);
        }

        assertEquals(OfflineBundleDiff.ModuleState.STALE, byId.get("io-fail").state);
        assertEquals(digest(ioOld), byId.get("io-fail").retainedDigest);
        assertEquals("network timeout", byId.get("io-fail").errorMessage);

        assertEquals(OfflineBundleDiff.ModuleState.STALE, byId.get("rt-fail").state);
        assertEquals(digest(rtOld), byId.get("rt-fail").retainedDigest);
        assertEquals("unexpected stream reset", byId.get("rt-fail").errorMessage);

        assertArrayEquals(ioOld, store.open("io-fail").readAllBytes());
        assertArrayEquals(rtOld, store.open("rt-fail").readAllBytes());
    }
}
