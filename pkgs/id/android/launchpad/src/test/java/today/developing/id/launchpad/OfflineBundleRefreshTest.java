package today.developing.id.launchpad;

import org.junit.Test;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.TreeSet;

import static org.junit.Assert.*;

public final class OfflineBundleRefreshTest {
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

    private static Set<String> setOf(String... ids) {
        return new TreeSet<String>(Arrays.asList(ids));
    }

    private static byte[] readAll(InputStream in) throws IOException {
        assertNotNull(in);
        try {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buf = new byte[1024];
            int n;
            while ((n = in.read(buf)) != -1) {
                out.write(buf, 0, n);
            }
            return out.toByteArray();
        } finally {
            in.close();
        }
    }

    private static void assertNoPartFiles(File filesDir) {
        File storeDir = new File(filesDir, "offline-modules");
        File[] children = storeDir.listFiles();
        if (children == null) return;
        for (File child : children) {
            assertFalse("Leftover temp file: " + child.getName(), child.getName().endsWith(".part"));
        }
    }

    private static String repeat(String value, int count) {
        StringBuilder sb = new StringBuilder(value.length() * count);
        for (int i = 0; i < count; i++) {
            sb.append(value);
        }
        return sb.toString();
    }

    @Test public void oracleCatalogUrlMatchesCanonicalOriginAndOfflinePath() {
        // Oracle: remote digest refresh always fetches the canonical HTTPS catalog.json endpoint.
        assertEquals(
                "https://id-launchpad.developing-today.workers.dev/try/player/catalog.json",
                OfflineBundleRefresh.CATALOG_URL);
        assertEquals(4 * 1024 * 1024, OfflineBundleRefresh.MAX_CATALOG_BYTES);
    }

    @Test public void oracleParseCatalogDigestsHandlesRealisticJsonAndPrecedence() {
        // Oracle: parses escaped strings, nested objects/arrays, numbers, booleans, and nulls;
        // prefers wasmSha256 over sha256 regardless of key order; falls back to sha256 only when
        // wasmSha256 is absent; returns an unmodifiable sorted map.
        String hZeta = digest(wasm(1));
        String hAlpha = digest(wasm(2));
        String hBeta = digest(wasm(3));
        String hFallback = digest(wasm(4));
        String hIgnoredFallback = digest(wasm(5));
        String hNullWasm = digest(wasm(6));

        String catalog = "[\n"
                + "  {\n"
                + "    \"id\": \"zeta-app\",\n"
                + "    \"title\": \"Zeta \\\"Quoted\\\" \\\\ \\/ \\b\\f\\n\\r\\t \\u2603\",\n"
                + "    \"qualityScore\": -12.5e+2,\n"
                + "    \"service\": false,\n"
                + "    \"featured\": true,\n"
                + "    \"extra\": null,\n"
                + "    \"nested\": {\"arr\": [1, 0, -0.25, 2E-1, {\"k\": \"v\"}]},\n"
                + "    \"wasmSha256\": \"" + hZeta + "\"\n"
                + "  },\n"
                + "  {\n"
                + "    \"id\": \"alpha\",\n"
                + "    \"sha256\": \"" + hIgnoredFallback + "\",\n"
                + "    \"wasmSha256\": \"" + hAlpha + "\"\n"
                + "  },\n"
                + "  {\n"
                + "    \"id\": \"beta\",\n"
                + "    \"wasmSha256\": \"" + hBeta + "\",\n"
                + "    \"sha256\": \"" + hIgnoredFallback + "\"\n"
                + "  },\n"
                + "  {\n"
                + "    \"id\": \"fallback-only\",\n"
                + "    \"sha256\": \"" + hFallback + "\"\n"
                + "  },\n"
                + "  {\n"
                + "    \"id\": \"invalid-wasm-blocks-fallback\",\n"
                + "    \"wasmSha256\": \"not-a-digest\",\n"
                + "    \"sha256\": \"" + hIgnoredFallback + "\"\n"
                + "  },\n"
                + "  {\n"
                + "    \"id\": \"null-wasm-blocks-fallback\",\n"
                + "    \"wasmSha256\": null,\n"
                + "    \"sha256\": \"" + hNullWasm + "\"\n"
                + "  },\n"
                + "  {\n"
                + "    \"id\": \"escaped-\\u0069d\",\n"
                + "    \"wasmSha256\": \"" + hFallback + "\"\n"
                + "  }\n"
                + "]";

        Map<String, String> parsed = OfflineBundleRefresh.parseCatalogDigests(catalog);
        assertEquals(
                Arrays.asList("alpha", "beta", "escaped-id", "fallback-only", "zeta-app"),
                new ArrayList<String>(parsed.keySet()));
        assertEquals(hAlpha, parsed.get("alpha"));
        assertEquals(hBeta, parsed.get("beta"));
        assertEquals(hFallback, parsed.get("fallback-only"));
        assertEquals(hFallback, parsed.get("escaped-id"));
        assertEquals(hZeta, parsed.get("zeta-app"));
        assertFalse(parsed.containsKey("invalid-wasm-blocks-fallback"));
        assertFalse(parsed.containsKey("null-wasm-blocks-fallback"));

        try {
            parsed.put("injected", hAlpha);
            fail("Expected unmodifiable map");
        } catch (UnsupportedOperationException expected) {
            assertFalse(parsed.containsKey("injected"));
        }
    }

    @Test public void oracleParseCatalogDigestsSkipsInvalidAndPoisonsConflicts() {
        // Oracle: invalid IDs, invalid/uppercase digests, non-string keys, missing digests,
        // conflicting duplicate object keys, and conflicting duplicate catalog IDs are dropped.
        String h1 = digest(wasm(10));
        String h2 = digest(wasm(11));
        String catalog = "["
                + "{\"id\":\"../evil\",\"wasmSha256\":\"" + h1 + "\"},"
                + "{\"id\":\"Upper\",\"wasmSha256\":\"" + h1 + "\"},"
                + "{\"id\":\"short-digest\",\"wasmSha256\":\"abcd\"},"
                + "{\"id\":\"upper-digest\",\"wasmSha256\":\"" + h1.toUpperCase() + "\"},"
                + "{\"id\":\"no-digest\",\"title\":\"Missing\"},"
                + "{\"id\":123,\"wasmSha256\":\"" + h1 + "\"},"
                + "{\"id\":\"dup-key-conflict\",\"wasmSha256\":\"" + h1 + "\",\"wasmSha256\":\"" + h2 + "\"},"
                + "{\"id\":\"dup-id-conflict\",\"wasmSha256\":\"" + h1 + "\"},"
                + "{\"id\":\"dup-id-conflict\",\"wasmSha256\":\"" + h2 + "\"},"
                + "{\"id\":\"dup-id-same\",\"wasmSha256\":\"" + h1 + "\"},"
                + "{\"id\":\"dup-id-same\",\"wasmSha256\":\"" + h1 + "\"},"
                + "{\"id\":\"valid-one\",\"wasmSha256\":\"" + h2 + "\"}"
                + "]";

        Map<String, String> parsed = OfflineBundleRefresh.parseCatalogDigests(catalog);
        Map<String, String> expected = new TreeMap<String, String>();
        expected.put("dup-id-same", h1);
        expected.put("valid-one", h2);
        assertEquals(expected, parsed);
    }

    @Test public void oracleParseCatalogDigestsFailsClosedOnMalformedAndOversizedJson() {
        // Oracle: null, empty, non-array, truncated, malformed, deeply nested, and oversized JSON
        // always return an empty map without throwing unchecked exceptions.
        String validHash = digest(wasm(1));
        String deep = "[" + "{\"id\":\"ok\",\"wasmSha256\":\"" + validHash + "\",\"x\":"
                + repeat("[", 70) + repeat("]", 70) + "}]";
        String oversized = repeat(" ", OfflineBundleRefresh.MAX_CATALOG_BYTES + 1);

        String[] badInputs = new String[]{
                null,
                "",
                "   \n\t ",
                "{}",
                "\"hello\"",
                "42",
                "true",
                "null",
                "[1]",
                "[\"not-object\"]",
                "[null]",
                "[[]]",
                "[{\"id\":\"ok\",\"wasmSha256\":\"" + validHash + "\"},]",
                "[{\"id\":\"ok\",\"wasmSha256\":\"" + validHash + "\"}] trailing",
                "[{\"id\":\"ok\",\"wasmSha256\":\"" + validHash + "\"",
                "[{\"id\":\"ok\",\"wasmSha256\":\"bad\\xescape\"}]",
                "[{\"id\":\"ok\nnewline\",\"wasmSha256\":\"" + validHash + "\"}]",
                "[{\"id\":\"ok\",\"wasmSha256\":\"\\u12\"}]",
                "[{\"id\":\"ok\",\"n\":01,\"wasmSha256\":\"" + validHash + "\"}]",
                "[{\"id\":\"ok\",\"n\":1.,\"wasmSha256\":\"" + validHash + "\"}]",
                "[{\"id\":\"ok\",\"n\":1e,\"wasmSha256\":\"" + validHash + "\"}]",
                "[{\"id\":\"ok\",\"wasmSha256\":\"" + validHash + "\",}]",
                "[{\"id\":\"ok\" \"wasmSha256\":\"" + validHash + "\"}]",
                deep,
                oversized
        };

        for (String bad : badInputs) {
            Map<String, String> result = OfflineBundleRefresh.parseCatalogDigests(bad);
            assertTrue("Expected empty map for input: " + (bad == oversized ? "<oversized>" : bad), result.isEmpty());
        }

        assertTrue(OfflineBundleRefresh.parseCatalogDigests(" [] \r\n ").isEmpty());
    }

    @Test public void oracleFilterInstalledDigestsComputesExactIntersection() {
        // Oracle: filtered output equals valid entries in remote ∩ installed ∩ allowed, sorted & unmodifiable.
        String h1 = digest(wasm(1));
        String h2 = digest(wasm(2));
        String h3 = digest(wasm(3));
        String h4 = digest(wasm(4));

        Map<String, String> remote = new LinkedHashMap<String, String>();
        remote.put("zeta", h1);
        remote.put("alpha", h2);
        remote.put("uninstalled", h3);
        remote.put("disallowed", h4);
        remote.put("bad-digest", "INVALID");
        remote.put("../evil", h1);

        Set<String> installed = setOf("alpha", "zeta", "disallowed", "local-only", "bad-digest", "../evil");
        Set<String> allowed = setOf("alpha", "zeta", "uninstalled", "bad-digest", "../evil");

        Map<String, String> filtered = OfflineBundleRefresh.filterInstalledDigests(remote, installed, allowed);
        assertEquals(Arrays.asList("alpha", "zeta"), new ArrayList<String>(filtered.keySet()));
        assertEquals(h2, filtered.get("alpha"));
        assertEquals(h1, filtered.get("zeta"));

        try {
            filtered.put("uninstalled", h3);
            fail("Expected unmodifiable map");
        } catch (UnsupportedOperationException expected) {
            assertFalse(filtered.containsKey("uninstalled"));
        }

        assertTrue(OfflineBundleRefresh.filterInstalledDigests(null, installed, allowed).isEmpty());
        assertTrue(OfflineBundleRefresh.filterInstalledDigests(remote, null, allowed).isEmpty());
        assertTrue(OfflineBundleRefresh.filterInstalledDigests(remote, installed, null).isEmpty());
        assertTrue(OfflineBundleRefresh.filterInstalledDigests(
                Collections.<String, String>emptyMap(), installed, allowed).isEmpty());
        assertTrue(OfflineBundleRefresh.filterInstalledDigests(
                remote, Collections.<String>emptySet(), allowed).isEmpty());
        assertTrue(OfflineBundleRefresh.filterInstalledDigests(
                remote, installed, Collections.<String>emptySet()).isEmpty());
    }

    @Test public void oracleRefreshInstalledSkipsUnchangedUpdatesChangedAndPreservesCorrupt() throws Exception {
        // Oracle: refreshInstalled fetches only changed or digest-missing installed+allowlisted modules;
        // unchanged modules trigger 0 fetches; corrupt downloads preserve previous valid bytes & digest;
        // uninstalled or non-allowlisted modules are never fetched.
        File files = Files.createTempDirectory("offline-refresh-wire").toFile();
        OfflineBundleStore store = new OfflineBundleStore(files);

        final byte[] unchanged = wasm(1);
        final byte[] changedOld = wasm(2);
        final byte[] changedNew = wasm(2, 99);
        final byte[] corruptOld = wasm(3);
        final byte[] legacyOld = wasm(4);
        final byte[] legacyNew = wasm(4, 55);
        final byte[] disallowedOld = wasm(5);

        store.installWithDigest("unchanged-app", new ByteArrayInputStream(unchanged), digest(unchanged));
        store.installWithDigest("changed-app", new ByteArrayInputStream(changedOld), digest(changedOld));
        store.installWithDigest("corrupt-app", new ByteArrayInputStream(corruptOld), digest(corruptOld));
        store.install("legacy-app", new ByteArrayInputStream(legacyOld));
        store.installWithDigest("disallowed-app", new ByteArrayInputStream(disallowedOld), digest(disallowedOld));

        Map<String, String> remote = new TreeMap<String, String>();
        remote.put("unchanged-app", digest(unchanged));
        remote.put("changed-app", digest(changedNew));
        remote.put("corrupt-app", digest(wasm(3, 88)));
        remote.put("legacy-app", digest(legacyNew));
        remote.put("disallowed-app", digest(wasm(5, 77)));
        remote.put("not-installed-app", digest(wasm(6)));

        Set<String> allowed = setOf("unchanged-app", "changed-app", "corrupt-app", "legacy-app", "not-installed-app");

        // All-unchanged check: zero fetches.
        Map<String, String> matching = new TreeMap<String, String>();
        matching.put("unchanged-app", digest(unchanged));
        final List<String> fetchedOnMatch = new ArrayList<String>();
        List<OfflineBundleDiff.RefreshOutcome> matchOutcomes = OfflineBundleRefresh.refreshInstalled(
                store, matching, allowed, new OfflineBundleStore.ModuleFetcher() {
                    @Override public InputStream open(String id) {
                        fetchedOnMatch.add(id);
                        throw new AssertionError("Should not fetch unchanged module: " + id);
                    }
                });
        assertTrue(fetchedOnMatch.isEmpty());
        assertFalse(matchOutcomes.isEmpty());

        final List<String> fetched = new ArrayList<String>();
        List<OfflineBundleDiff.RefreshOutcome> outcomes = OfflineBundleRefresh.refreshInstalled(
                store, remote, allowed, new OfflineBundleStore.ModuleFetcher() {
                    @Override public InputStream open(String id) throws IOException {
                        fetched.add(id);
                        if ("changed-app".equals(id)) return new ByteArrayInputStream(changedNew);
                        if ("legacy-app".equals(id)) return new ByteArrayInputStream(legacyNew);
                        if ("corrupt-app".equals(id)) return new ByteArrayInputStream(wasm(9, 9, 9));
                        throw new AssertionError("Unexpected fetch for module: " + id);
                    }
                });

        assertEquals(
                new HashSet<String>(Arrays.asList("changed-app", "corrupt-app", "legacy-app")),
                new HashSet<String>(fetched));

        Map<String, OfflineBundleDiff.RefreshOutcome> byId =
                new HashMap<String, OfflineBundleDiff.RefreshOutcome>();
        for (OfflineBundleDiff.RefreshOutcome outcome : outcomes) {
            byId.put(outcome.id, outcome);
        }

        assertEquals(OfflineBundleDiff.ModuleState.UNCHANGED, byId.get("unchanged-app").state);
        assertEquals(OfflineBundleDiff.ModuleState.UNCHANGED, byId.get("changed-app").state);
        assertEquals(OfflineBundleDiff.ModuleState.UNCHANGED, byId.get("legacy-app").state);
        assertEquals(OfflineBundleDiff.ModuleState.STALE, byId.get("corrupt-app").state);
        assertEquals(digest(corruptOld), byId.get("corrupt-app").retainedDigest);
        assertEquals(OfflineBundleDiff.ModuleState.REMOVED, byId.get("disallowed-app").state);

        assertArrayEquals(unchanged, readAll(store.open("unchanged-app")));
        assertArrayEquals(changedNew, readAll(store.open("changed-app")));
        assertArrayEquals(legacyNew, readAll(store.open("legacy-app")));
        assertArrayEquals(corruptOld, readAll(store.open("corrupt-app")));
        assertArrayEquals(disallowedOld, readAll(store.open("disallowed-app")));
        assertFalse(store.isInstalled("not-installed-app"));

        Map<String, String> persisted = store.readDigests();
        assertEquals(digest(unchanged), persisted.get("unchanged-app"));
        assertEquals(digest(changedNew), persisted.get("changed-app"));
        assertEquals(digest(legacyNew), persisted.get("legacy-app"));
        assertEquals(digest(corruptOld), persisted.get("corrupt-app"));
        assertEquals(digest(disallowedOld), persisted.get("disallowed-app"));
        assertNoPartFiles(files);
    }

    @Test public void oracleRefreshInstalledHandlesNullAndEmptyInputsSafely() throws Exception {
        // Oracle: null store/digests/allowlist/fetcher or empty store returns empty list without fetching.
        File files = Files.createTempDirectory("offline-refresh-empty").toFile();
        OfflineBundleStore store = new OfflineBundleStore(files);
        Map<String, String> remote = Collections.singletonMap("chess", digest(wasm(1)));
        Set<String> allowed = setOf("chess");
        OfflineBundleStore.ModuleFetcher neverFetch = new OfflineBundleStore.ModuleFetcher() {
            @Override public InputStream open(String id) {
                throw new AssertionError("Should never fetch: " + id);
            }
        };

        assertTrue(OfflineBundleRefresh.refreshInstalled(null, remote, allowed, neverFetch).isEmpty());
        assertTrue(OfflineBundleRefresh.refreshInstalled(store, null, allowed, neverFetch).isEmpty());
        assertTrue(OfflineBundleRefresh.refreshInstalled(store, remote, null, neverFetch).isEmpty());
        assertTrue(OfflineBundleRefresh.refreshInstalled(store, remote, allowed, null).isEmpty());
        assertTrue(OfflineBundleRefresh.refreshInstalled(
                store, Collections.<String, String>emptyMap(), allowed, neverFetch).isEmpty());
        assertTrue(OfflineBundleRefresh.refreshInstalled(
                store, remote, Collections.<String>emptySet(), neverFetch).isEmpty());
        // Empty store must not download even when remote and allowed match.
        assertTrue(OfflineBundleRefresh.refreshInstalled(store, remote, allowed, neverFetch).isEmpty());
    }
}
