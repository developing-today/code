package today.developing.id.launchpad;

import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.TreeSet;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

/**
 * Pure-JVM regression suite for {@link OfflineBundleRefresh} covering catalog digest
 * parsing, fail-closed malformed input handling, triple-intersection filtering,
 * installed-only refresh orchestration, and outcome aggregation helpers.
 */
public final class OfflineBundleRefresh2354zTest {

    @Rule
    public final TemporaryFolder tempFolder = new TemporaryFolder();

    private static byte[] wasm(int... payload) {
        byte[] bytes = new byte[8 + payload.length];
        byte[] header = {0, 0x61, 0x73, 0x6d, 1, 0, 0, 0};
        System.arraycopy(header, 0, bytes, 0, header.length);
        for (int i = 0; i < payload.length; i++) {
            bytes[8 + i] = (byte) payload[i];
        }
        return bytes;
    }

    @Test
    public void parseCatalogDigestsPrefersWasmSha256AndFallsBackToSha256() {
        String digestA = OfflineBundleDiff.sha256Hex(wasm(1));
        String digestFallback = OfflineBundleDiff.sha256Hex(wasm(2));
        String digestB = OfflineBundleDiff.sha256Hex(wasm(3));

        String json = "["
                + "{\"id\":\"alpha\",\"sha256\":\"" + digestFallback + "\",\"wasmSha256\":\"" + digestA + "\"},"
                + "{\"id\":\"beta\",\"sha256\":\"" + digestB + "\"}"
                + "]";

        Map<String, String> parsed = OfflineBundleRefresh.parseCatalogDigests(json);
        assertEquals(2, parsed.size());
        assertEquals(digestA, parsed.get("alpha"));
        assertEquals(digestB, parsed.get("beta"));
    }

    @Test
    public void parseCatalogDigestsFailsClosedOnNullEmptyMalformedOrTrailingData() {
        assertTrue(OfflineBundleRefresh.parseCatalogDigests(null).isEmpty());
        assertTrue(OfflineBundleRefresh.parseCatalogDigests("").isEmpty());
        assertTrue(OfflineBundleRefresh.parseCatalogDigests("[]").isEmpty());
        assertTrue(OfflineBundleRefresh.parseCatalogDigests("{}").isEmpty());
        assertTrue(OfflineBundleRefresh.parseCatalogDigests("[{\"id\":\"a\"").isEmpty());
        assertTrue(OfflineBundleRefresh.parseCatalogDigests("[] trailing").isEmpty());
    }

    @Test
    public void filterInstalledDigestsRequiresValidIdValidDigestInstalledAndAllowed() {
        String validDigest = OfflineBundleDiff.sha256Hex(wasm(10));
        Map<String, String> remote = new TreeMap<String, String>();
        remote.put("keep", validDigest);
        remote.put("not-installed", validDigest);
        remote.put("not-allowed", validDigest);
        remote.put("bad-digest", "1234");
        remote.put("INVALID_ID", validDigest);

        Set<String> installed = new HashSet<String>(Arrays.asList("keep", "not-allowed", "bad-digest", "INVALID_ID"));
        Set<String> allowed = new HashSet<String>(Arrays.asList("keep", "not-installed", "bad-digest", "INVALID_ID"));

        Map<String, String> filtered = OfflineBundleRefresh.filterInstalledDigests(remote, installed, allowed);
        assertEquals(Collections.singletonMap("keep", validDigest), filtered);

        assertTrue(OfflineBundleRefresh.filterInstalledDigests(null, installed, allowed).isEmpty());
        assertTrue(OfflineBundleRefresh.filterInstalledDigests(remote, Collections.<String>emptySet(), allowed).isEmpty());
        assertTrue(OfflineBundleRefresh.filterInstalledDigests(remote, installed, Collections.<String>emptySet()).isEmpty());
    }

    @Test
    public void planAndRefreshInstalledNeverFetchUninstalledOrDisallowedModules() throws Exception {
        OfflineBundleStore store = new OfflineBundleStore(tempFolder.newFolder("files"));
        final byte[] chessV1 = wasm(1, 2);
        final byte[] chessV2 = wasm(1, 2, 3);
        final byte[] notesV1 = wasm(9);

        String chessDigestV1 = OfflineBundleDiff.sha256Hex(chessV1);
        String chessDigestV2 = OfflineBundleDiff.sha256Hex(chessV2);
        String notesDigestV1 = OfflineBundleDiff.sha256Hex(notesV1);
        String extraDigest = OfflineBundleDiff.sha256Hex(wasm(77));

        store.installWithDigest("chess", new ByteArrayInputStream(chessV1), chessDigestV1);
        store.installWithDigest("notes", new ByteArrayInputStream(notesV1), notesDigestV1);

        Map<String, String> remote = new TreeMap<String, String>();
        remote.put("chess", chessDigestV2);
        remote.put("notes", notesDigestV1);
        remote.put("uninstalled", extraDigest);
        remote.put("blocked", extraDigest);

        Set<String> allowed = new HashSet<String>(Arrays.asList("chess", "notes", "uninstalled"));

        OfflineBundleDiff.RefreshPlan plan = OfflineBundleRefresh.planInstalledRefresh(store, remote, allowed);
        assertEquals(Collections.singleton("chess"), plan.toDownload);
        assertEquals(Collections.singleton("notes"), plan.unchanged);
        assertTrue(plan.removed.isEmpty());

        final Set<String> fetched = new TreeSet<String>();
        List<OfflineBundleDiff.RefreshOutcome> outcomes = OfflineBundleRefresh.refreshInstalled(
                store, remote, allowed, new OfflineBundleStore.ModuleFetcher() {
                    @Override
                    public InputStream open(String id) throws IOException {
                        fetched.add(id);
                        if ("chess".equals(id)) {
                            return new ByteArrayInputStream(chessV2);
                        }
                        throw new IOException("unexpected fetch: " + id);
                    }
                });

        assertEquals(Collections.singleton("chess"), fetched);
        assertFalse(OfflineBundleRefresh.hasFailures(outcomes));
        assertEquals(2, OfflineBundleRefresh.countByState(outcomes, OfflineBundleDiff.ModuleState.UNCHANGED));
        assertEquals(new TreeSet<String>(Arrays.asList("chess", "notes")),
                OfflineBundleRefresh.idsByState(outcomes, OfflineBundleDiff.ModuleState.UNCHANGED));
        assertEquals(chessDigestV2, store.readDigests().get("chess"));
    }

    @Test
    public void outcomeAggregationHelpersHandleFailuresNullsAndEmptyLists() {
        assertFalse(OfflineBundleRefresh.hasFailures(null));
        assertFalse(OfflineBundleRefresh.hasFailures(Collections.<OfflineBundleDiff.RefreshOutcome>emptyList()));
        assertEquals(0, OfflineBundleRefresh.countByState(null, OfflineBundleDiff.ModuleState.STALE));
        assertTrue(OfflineBundleRefresh.idsByState(null, OfflineBundleDiff.ModuleState.MISSING).isEmpty());

        List<OfflineBundleDiff.RefreshOutcome> mixed = Arrays.asList(
                new OfflineBundleDiff.RefreshOutcome("a", OfflineBundleDiff.ModuleState.UNCHANGED, "d1", "d1", null),
                new OfflineBundleDiff.RefreshOutcome("b", OfflineBundleDiff.ModuleState.STALE, "d2", "d3", "timeout"),
                new OfflineBundleDiff.RefreshOutcome("c", OfflineBundleDiff.ModuleState.MISSING, null, "d4", "404"),
                null
        );

        assertTrue(OfflineBundleRefresh.hasFailures(mixed));
        assertEquals(1, OfflineBundleRefresh.countByState(mixed, OfflineBundleDiff.ModuleState.STALE));
        assertEquals(1, OfflineBundleRefresh.countByState(mixed, OfflineBundleDiff.ModuleState.MISSING));
        assertEquals(Collections.singleton("b"),
                OfflineBundleRefresh.idsByState(mixed, OfflineBundleDiff.ModuleState.STALE));
        assertEquals(Collections.singleton("c"),
                OfflineBundleRefresh.idsByState(mixed, OfflineBundleDiff.ModuleState.MISSING));
        assertTrue(OfflineBundleRefresh.idsByState(mixed, null).isEmpty());
    }
}
