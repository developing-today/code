package today.developing.id.launchpad;

import org.junit.Test;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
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

public final class OfflineBundleDiffTest {
    private static byte[] wasm(int... payload) {
        byte[] bytes = new byte[8 + payload.length];
        byte[] header = {0, 0x61, 0x73, 0x6d, 1, 0, 0, 0};
        System.arraycopy(header, 0, bytes, 0, header.length);
        for (int i = 0; i < payload.length; i++) {
            bytes[8 + i] = (byte) payload[i];
        }
        return bytes;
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

    private static Set<String> setOf(String... ids) {
        return new TreeSet<String>(Arrays.asList(ids));
    }

    private static String repeat(char ch, int count) {
        StringBuilder sb = new StringBuilder(count);
        for (int i = 0; i < count; i++) sb.append(ch);
        return sb.toString();
    }

    private static String digest(byte[] bytes) {
        return OfflineBundleDiff.sha256Hex(bytes);
    }

    private static void assertPlanPartitionInvariant(
            OfflineBundleDiff.RefreshPlan plan,
            Map<String, String> remote) {
        Set<String> union = new TreeSet<String>();
        union.addAll(plan.toDownload);
        union.addAll(plan.unchanged);
        assertEquals(new TreeSet<String>(remote.keySet()), union);

        Set<String> overlap = new TreeSet<String>(plan.toDownload);
        overlap.retainAll(plan.unchanged);
        assertTrue(overlap.isEmpty());

        assertTrue(plan.toDownload.containsAll(plan.stale));

        Set<String> removedOverlapRemote = new TreeSet<String>(plan.removed);
        removedOverlapRemote.retainAll(remote.keySet());
        assertTrue(removedOverlapRemote.isEmpty());
    }

    private static void assertNoPartFiles(File filesDir) {
        File storeDir = new File(filesDir, "offline-modules");
        File[] children = storeDir.listFiles();
        if (children == null) return;
        for (File child : children) {
            assertFalse("Leftover temp file: " + child.getName(), child.getName().endsWith(".part"));
        }
    }

    @Test public void oracleEmptyLocalDownloadsAllRemoteModules() {
        // Oracle: with no installed digests, every remote module must be scheduled for download.
        Map<String, String> remote = new LinkedHashMap<String, String>();
        remote.put("notebook", digest(wasm(2)));
        remote.put("chess", digest(wasm(1)));

        OfflineBundleDiff.RefreshPlan plan = OfflineBundleDiff.plan(Collections.<String, String>emptyMap(), remote);
        assertTrue(plan.hasDownloads());
        assertEquals(setOf("chess", "notebook"), plan.toDownload);
        assertTrue(plan.unchanged.isEmpty());
        assertTrue(plan.removed.isEmpty());
        assertTrue(plan.stale.isEmpty());
        assertEquals(OfflineBundleDiff.ModuleState.MISSING, plan.stateOf("chess"));
        assertEquals(OfflineBundleDiff.ModuleState.MISSING, plan.stateOf("notebook"));
        assertNull(plan.stateOf("unknown"));
        assertPlanPartitionInvariant(plan, remote);
    }

    @Test public void oracleIdenticalDigestsSkipAllDownloads() {
        // Oracle: identical local and remote SHA-256 digests produce zero downloads.
        String chessHash = digest(wasm(1, 2));
        String notesHash = digest(wasm(3, 4));
        Map<String, String> local = new HashMap<String, String>();
        local.put("chess", chessHash);
        local.put("notebook", notesHash);
        Map<String, String> remote = new LinkedHashMap<String, String>();
        remote.put("notebook", notesHash);
        remote.put("chess", chessHash);

        OfflineBundleDiff.RefreshPlan plan = OfflineBundleDiff.plan(local, remote);
        assertFalse(plan.hasDownloads());
        assertTrue(plan.toDownload.isEmpty());
        assertEquals(setOf("chess", "notebook"), plan.unchanged);
        assertTrue(plan.removed.isEmpty());
        assertTrue(plan.stale.isEmpty());
        assertEquals(OfflineBundleDiff.ModuleState.UNCHANGED, plan.stateOf("chess"));
        assertPlanPartitionInvariant(plan, remote);
    }

    @Test public void oracleMixedSetPartitionsAddedChangedUnchangedRemoved() {
        // Oracle: toDownload U unchanged == remote keys (disjoint); stale = changed subset; removed = local \ remote.
        String same = digest(wasm(10));
        String oldChess = digest(wasm(1));
        String newChess = digest(wasm(1, 99));
        String addedHash = digest(wasm(7));
        String removedHash = digest(wasm(8));

        Map<String, String> local = new HashMap<String, String>();
        local.put("same-app", same);
        local.put("chess", oldChess);
        local.put("retired-app", removedHash);

        Map<String, String> remote = new HashMap<String, String>();
        remote.put("same-app", same);
        remote.put("chess", newChess);
        remote.put("new-app", addedHash);

        OfflineBundleDiff.RefreshPlan plan = OfflineBundleDiff.plan(local, remote);
        assertEquals(setOf("chess", "new-app"), plan.toDownload);
        assertEquals(setOf("chess"), plan.stale);
        assertEquals(setOf("same-app"), plan.unchanged);
        assertEquals(setOf("retired-app"), plan.removed);
        assertEquals(OfflineBundleDiff.ModuleState.UNCHANGED, plan.stateOf("same-app"));
        assertEquals(OfflineBundleDiff.ModuleState.STALE, plan.stateOf("chess"));
        assertEquals(OfflineBundleDiff.ModuleState.MISSING, plan.stateOf("new-app"));
        assertEquals(OfflineBundleDiff.ModuleState.REMOVED, plan.stateOf("retired-app"));
        assertPlanPartitionInvariant(plan, remote);

        // Order check: sets are deterministically sorted.
        assertEquals(Arrays.asList("chess", "new-app"), new ArrayList<String>(plan.toDownload));
    }

    @Test public void oraclePlanRejectsInvalidRemoteAndIgnoresInvalidLocal() {
        // Oracle: invalid remote entries fail closed with IllegalArgumentException; invalid local entries are ignored.
        final String validHash = digest(wasm(1));
        Map<String, String> badLocal = new HashMap<String, String>();
        badLocal.put("../evil", validHash);
        badLocal.put("chess", "NOTHEX");
        badLocal.put("valid-same", validHash);
        Map<String, String> remote = new HashMap<String, String>();
        remote.put("valid-same", validHash);
        remote.put("chess", validHash);

        OfflineBundleDiff.RefreshPlan plan = OfflineBundleDiff.plan(badLocal, remote);
        assertEquals(setOf("valid-same"), plan.unchanged);
        assertEquals(setOf("chess"), plan.toDownload);
        assertTrue(plan.stale.isEmpty());
        assertTrue(plan.removed.isEmpty());
        assertPlanPartitionInvariant(plan, remote);

        final Map<String, String> badRemoteId = Collections.singletonMap("../chess", validHash);
        try {
            OfflineBundleDiff.plan(Collections.<String, String>emptyMap(), badRemoteId);
            fail("Expected IllegalArgumentException for invalid remote ID");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("ID"));
        }

        final Map<String, String> badRemoteDigest = Collections.singletonMap("chess", repeat('A', 64));
        try {
            OfflineBundleDiff.plan(Collections.<String, String>emptyMap(), badRemoteDigest);
            fail("Expected IllegalArgumentException for uppercase SHA-256 digest");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("SHA-256"));
        }
    }

    @Test public void oracleManifestRoundTripIsDeterministicAndSorted() {
        // Oracle: formatting produces byte-identical sorted UTF-8 TSV regardless of input map order.
        String h1 = digest(wasm(1));
        String h2 = digest(wasm(2));
        String h3 = digest(wasm(3));

        Map<String, String> first = new LinkedHashMap<String, String>();
        first.put("zeta", h3);
        first.put("alpha", h1);
        first.put("middle-2", h2);

        Map<String, String> second = new LinkedHashMap<String, String>();
        second.put("middle-2", h2);
        second.put("zeta", h3);
        second.put("alpha", h1);

        String formatted1 = OfflineBundleDiff.formatManifest(first);
        String formatted2 = OfflineBundleDiff.formatManifest(second);
        assertEquals(formatted1, formatted2);
        assertEquals(
                "alpha\t" + h1 + "\n"
                        + "middle-2\t" + h2 + "\n"
                        + "zeta\t" + h3 + "\n",
                formatted1);

        Map<String, String> parsed = OfflineBundleDiff.parseManifest(formatted1);
        assertEquals(new TreeMap<String, String>(first), parsed);
        assertEquals(formatted1, OfflineBundleDiff.formatManifest(parsed));
    }

    @Test public void oracleCorruptManifestLinesAreIgnoredOrPoisonedSafely() {
        // Oracle: malformed, truncated, invalid-ID, invalid-digest, and conflicting duplicate lines never throw
        // and never produce untrusted entries.
        String h1 = digest(wasm(1));
        String h2 = digest(wasm(2));
        String h3 = digest(wasm(3));
        String corrupt = ""
                + "\n"
                + "no-tab-at-all\n"
                + "\t" + h1 + "\n"
                + "too-many\t" + h1 + "\textra\n"
                + "../escape\t" + h1 + "\n"
                + "-leading-dash\t" + h1 + "\n"
                + "short-hex\tabcd\n"
                + "upper-hex\t" + h1.toUpperCase() + "\n"
                + "long-hex\t" + h1 + "0\n"
                + "non-hex\t" + repeat('z', 64) + "\n"
                + "good-crlf\t" + h1 + "\r\n"
                + "dup-same\t" + h2 + "\n"
                + "dup-same\t" + h2 + "\n"
                + "dup-conflict\t" + h1 + "\n"
                + "dup-conflict\t" + h3 + "\n"
                + "truncated-at-eof\t" + h1.substring(0, 12);

        Map<String, String> parsed = OfflineBundleDiff.parseManifest(corrupt);
        Map<String, String> expected = new TreeMap<String, String>();
        expected.put("good-crlf", h1);
        expected.put("dup-same", h2);
        assertEquals(expected, parsed);
        assertFalse(parsed.containsKey("dup-conflict"));
        assertTrue(OfflineBundleDiff.parseManifest(null).isEmpty());
        assertTrue(OfflineBundleDiff.parseManifest("").isEmpty());
    }

    @Test public void oracleFormatManifestRejectsInvalidEntries() {
        // Oracle: writer refuses to persist invalid IDs or non-canonical SHA-256 digests.
        String h = digest(wasm(1));
        for (String badId : new String[]{null, "", "../x", "Upper", "a/b", "a\tb", repeat('a', 81)}) {
            Map<String, String> map = new HashMap<String, String>();
            map.put(badId, h);
            try {
                OfflineBundleDiff.formatManifest(map);
                fail("Expected IllegalArgumentException for bad ID: " + badId);
            } catch (IllegalArgumentException expected) {
                assertNotNull(expected.getMessage());
            }
        }
        for (String badDigest : new String[]{null, "", h.substring(0, 63), h + "a", h.toUpperCase(), repeat('g', 64)}) {
            Map<String, String> map = new HashMap<String, String>();
            map.put("chess", badDigest);
            try {
                OfflineBundleDiff.formatManifest(map);
                fail("Expected IllegalArgumentException for bad digest: " + badDigest);
            } catch (IllegalArgumentException expected) {
                assertNotNull(expected.getMessage());
            }
        }
    }

    @Test public void oracleInstallWithDigestVerifiesAndPreservesPriorModuleOnFailure() throws Exception {
        // Oracle: installWithDigest atomically records valid modules & digests; checksum mismatch, invalid WASM,
        // or truncated streams fail closed and leave prior module bytes and digest untouched.
        File files = Files.createTempDirectory("offline-diff-install").toFile();
        OfflineBundleStore store = new OfflineBundleStore(files);
        byte[] v1 = wasm(1, 2, 3);
        String v1Hash = digest(v1);
        byte[] v2 = wasm(4, 5, 6, 7);
        String v2Hash = digest(v2);

        store.installWithDigest("chess", new ByteArrayInputStream(v1), v1Hash);
        assertEquals(Collections.singletonMap("chess", v1Hash), store.readDigests());
        assertArrayEquals(v1, readAll(store.open("chess")));
        assertNoPartFiles(files);

        // Wrong digest for valid WASM bytes -> rejected, v1 preserved.
        try {
            store.installWithDigest("chess", new ByteArrayInputStream(v2), digest(wasm(99)));
            fail("Expected IOException for checksum mismatch");
        } catch (IOException expected) {
            assertTrue(expected.getMessage().contains("checksum"));
        }
        assertArrayEquals(v1, readAll(store.open("chess")));
        assertEquals(Collections.singletonMap("chess", v1Hash), store.readDigests());
        assertNoPartFiles(files);

        // Invalid WASM bytes even with matching SHA-256 -> rejected, v1 preserved.
        byte[] notWasm = new byte[]{9, 8, 7, 6, 5, 4, 3, 2, 1};
        try {
            store.installWithDigest("chess", new ByteArrayInputStream(notWasm), digest(notWasm));
            fail("Expected IOException for invalid WebAssembly header");
        } catch (IOException expected) {
            assertTrue(expected.getMessage().contains("WebAssembly"));
        }
        assertArrayEquals(v1, readAll(store.open("chess")));
        assertEquals(Collections.singletonMap("chess", v1Hash), store.readDigests());
        assertNoPartFiles(files);

        // Invalid digest format -> IllegalArgumentException before touching disk.
        try {
            store.installWithDigest("chess", new ByteArrayInputStream(v2), "bad");
            fail("Expected IllegalArgumentException for malformed digest");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("SHA-256"));
        }
        assertArrayEquals(v1, readAll(store.open("chess")));

        // Valid v2 replaces both module and digest atomically.
        store.installWithDigest("chess", new ByteArrayInputStream(v2), v2Hash);
        assertArrayEquals(v2, readAll(store.open("chess")));
        assertEquals(Collections.singletonMap("chess", v2Hash), store.readDigests());
        assertNoPartFiles(files);
    }

    @Test public void oracleRemoveDropsBothModuleAndDigestLeavingSiblingsIntact() throws Exception {
        // Oracle: remove(id) clears both the wasm file and its manifest line without touching siblings;
        // removing the final module deletes digests.tsv cleanly.
        File files = Files.createTempDirectory("offline-diff-remove").toFile();
        OfflineBundleStore store = new OfflineBundleStore(files);
        byte[] chess = wasm(1);
        byte[] notes = wasm(2);
        String chessHash = digest(chess);
        String notesHash = digest(notes);

        store.installWithDigest("chess", new ByteArrayInputStream(chess), chessHash);
        store.installWithDigest("notebook", new ByteArrayInputStream(notes), notesHash);
        File manifest = new File(new File(files, "offline-modules"), OfflineBundleDiff.MANIFEST_FILE);
        assertTrue(manifest.isFile());

        assertTrue(store.remove("chess"));
        assertFalse(store.isInstalled("chess"));
        assertEquals(Collections.singletonMap("notebook", notesHash), store.readDigests());
        assertArrayEquals(notes, readAll(store.open("notebook")));
        assertEquals("notebook\t" + notesHash + "\n",
                new String(Files.readAllBytes(manifest.toPath()), StandardCharsets.UTF_8));

        assertTrue(store.remove("notebook"));
        assertTrue(store.readDigests().isEmpty());
        assertFalse(manifest.exists());
    }

    @Test public void oracleLegacyInstallInvalidatesStaleDigestAndMissingWasmOmitsDigest() throws Exception {
        // Oracle: unverified install drops stale digest; externally deleted wasm is excluded from readDigests.
        File files = Files.createTempDirectory("offline-diff-stale-manifest").toFile();
        OfflineBundleStore store = new OfflineBundleStore(files);
        byte[] v1 = wasm(1);
        byte[] v2 = wasm(2);
        String v1Hash = digest(v1);
        String v2Hash = digest(v2);

        store.installWithDigest("chess", new ByteArrayInputStream(v1), v1Hash);
        store.installWithDigest("notebook", new ByteArrayInputStream(v2), v2Hash);
        assertEquals(2, store.readDigests().size());

        // Legacy install replaces chess bytes without a verified digest; chess digest must be dropped.
        store.install("chess", new ByteArrayInputStream(wasm(3)));
        Map<String, String> afterLegacy = store.readDigests();
        assertFalse(afterLegacy.containsKey("chess"));
        assertEquals(v2Hash, afterLegacy.get("notebook"));

        // External deletion of notebook-web.wasm must cause readDigests to omit notebook.
        File notebookFile = new File(new File(files, "offline-modules"), "notebook-web.wasm");
        assertTrue(notebookFile.delete());
        assertTrue(store.readDigests().isEmpty());
    }

    @Test public void oracleRefreshSkipsUnchangedFetchesOnlyChangedAndKeepsStaleOnFailure() throws Exception {
        // Oracle: end-to-end differential refresh never invokes fetcher for unchanged modules, fetches changed
        // modules, retains previous valid module with STALE state on failed refetch, and reports REMOVED without wiping.
        File files = Files.createTempDirectory("offline-diff-refresh").toFile();
        OfflineBundleStore store = new OfflineBundleStore(files);

        final byte[] unchangedBytes = wasm(1);
        final byte[] changedOld = wasm(2);
        final byte[] changedNew = wasm(2, 42);
        final byte[] failOld = wasm(3);
        final byte[] removedBytes = wasm(4);
        final byte[] addedBytes = wasm(5);

        store.installWithDigest("unchanged-app", new ByteArrayInputStream(unchangedBytes), digest(unchangedBytes));
        store.installWithDigest("changed-app", new ByteArrayInputStream(changedOld), digest(changedOld));
        store.installWithDigest("flaky-app", new ByteArrayInputStream(failOld), digest(failOld));
        store.installWithDigest("removed-app", new ByteArrayInputStream(removedBytes), digest(removedBytes));

        Map<String, String> remote = new TreeMap<String, String>();
        remote.put("unchanged-app", digest(unchangedBytes));
        remote.put("changed-app", digest(changedNew));
        remote.put("flaky-app", digest(wasm(3, 99)));
        remote.put("added-app", digest(addedBytes));
        remote.put("missing-fail-app", digest(wasm(6)));

        // Zero-download sanity check when remote matches installed exactly.
        final List<String> fetchedOnMatch = new ArrayList<String>();
        Map<String, String> exactMatch = new TreeMap<String, String>(store.readDigests());
        store.refresh(exactMatch, new OfflineBundleStore.ModuleFetcher() {
            @Override public InputStream open(String id) {
                fetchedOnMatch.add(id);
                throw new AssertionError("Should not fetch unchanged module: " + id);
            }
        });
        assertTrue(fetchedOnMatch.isEmpty());

        final List<String> fetched = new ArrayList<String>();
        List<OfflineBundleDiff.RefreshOutcome> outcomes = store.refresh(remote, new OfflineBundleStore.ModuleFetcher() {
            @Override public InputStream open(String id) throws IOException {
                fetched.add(id);
                if ("changed-app".equals(id)) return new ByteArrayInputStream(changedNew);
                if ("added-app".equals(id)) return new ByteArrayInputStream(addedBytes);
                if ("flaky-app".equals(id)) throw new IOException("network timeout");
                if ("missing-fail-app".equals(id)) return null;
                throw new AssertionError("Unexpected fetch for module: " + id);
            }
        });

        assertEquals(new HashSet<String>(Arrays.asList("added-app", "changed-app", "flaky-app", "missing-fail-app")),
                new HashSet<String>(fetched));
        assertFalse(fetched.contains("unchanged-app"));
        assertFalse(fetched.contains("removed-app"));

        Map<String, OfflineBundleDiff.RefreshOutcome> byId =
                new TreeMap<String, OfflineBundleDiff.RefreshOutcome>();
        for (OfflineBundleDiff.RefreshOutcome outcome : outcomes) {
            byId.put(outcome.id, outcome);
        }

        assertEquals(OfflineBundleDiff.ModuleState.UNCHANGED, byId.get("unchanged-app").state);
        assertEquals(OfflineBundleDiff.ModuleState.UNCHANGED, byId.get("changed-app").state);
        assertEquals(OfflineBundleDiff.ModuleState.UNCHANGED, byId.get("added-app").state);

        OfflineBundleDiff.RefreshOutcome flaky = byId.get("flaky-app");
        assertEquals(OfflineBundleDiff.ModuleState.STALE, flaky.state);
        assertEquals(digest(failOld), flaky.retainedDigest);
        assertEquals(remote.get("flaky-app"), flaky.expectedDigest);
        assertTrue(flaky.error.contains("network timeout"));

        OfflineBundleDiff.RefreshOutcome missingFail = byId.get("missing-fail-app");
        assertEquals(OfflineBundleDiff.ModuleState.MISSING, missingFail.state);
        assertNull(missingFail.retainedDigest);

        OfflineBundleDiff.RefreshOutcome removed = byId.get("removed-app");
        assertEquals(OfflineBundleDiff.ModuleState.REMOVED, removed.state);
        assertEquals(digest(removedBytes), removed.retainedDigest);

        // Verify disk state: changed & added updated, flaky retained old bytes, removed not wiped.
        assertArrayEquals(unchangedBytes, readAll(store.open("unchanged-app")));
        assertArrayEquals(changedNew, readAll(store.open("changed-app")));
        assertArrayEquals(addedBytes, readAll(store.open("added-app")));
        assertArrayEquals(failOld, readAll(store.open("flaky-app")));
        assertArrayEquals(removedBytes, readAll(store.open("removed-app")));
        assertFalse(store.isInstalled("missing-fail-app"));

        Map<String, String> persisted = store.readDigests();
        assertEquals(digest(unchangedBytes), persisted.get("unchanged-app"));
        assertEquals(digest(changedNew), persisted.get("changed-app"));
        assertEquals(digest(addedBytes), persisted.get("added-app"));
        assertEquals(digest(failOld), persisted.get("flaky-app"));
        assertEquals(digest(removedBytes), persisted.get("removed-app"));
        assertFalse(persisted.containsKey("missing-fail-app"));
        assertNoPartFiles(files);
    }

    @Test public void oracleMatchesDigestAndHexRoundTrip() {
        // Oracle: known empty-input SHA-256 vector matches FIPS 180-4 constant; mismatch returns false.
        String emptySha256 = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        assertEquals(emptySha256, OfflineBundleDiff.sha256Hex(new byte[0]));
        assertTrue(OfflineBundleDiff.matchesDigest(new byte[0], emptySha256));
        assertFalse(OfflineBundleDiff.matchesDigest(new byte[]{1}, emptySha256));
        assertFalse(OfflineBundleDiff.matchesDigest(null, emptySha256));
        assertFalse(OfflineBundleDiff.matchesDigest(new byte[0], emptySha256.toUpperCase()));
    }

    @Test public void oracleRefreshPlanQueriesAndNullSafety() {
        OfflineBundleDiff.RefreshPlan empty = new OfflineBundleDiff.RefreshPlan(null, null, null, null);
        assertTrue(empty.isUpToDate());
        assertFalse(empty.hasChanges());
        assertFalse(empty.hasDownloads());
        assertEquals(0, empty.downloadCount());
        assertEquals(0, empty.totalRemoteCount());

        OfflineBundleDiff.RefreshPlan removedOnly = new OfflineBundleDiff.RefreshPlan(
                Collections.<String>emptySet(),
                setOf("chess"),
                setOf("old-app"),
                Collections.<String>emptySet());
        assertFalse(removedOnly.hasDownloads());
        assertTrue(removedOnly.hasChanges());
        assertFalse(removedOnly.isUpToDate());
        assertEquals(0, removedOnly.downloadCount());
        assertEquals(1, removedOnly.totalRemoteCount());

        OfflineBundleDiff.RefreshPlan mixed = new OfflineBundleDiff.RefreshPlan(
                setOf("chess", "notes"),
                setOf("pong"),
                Collections.<String>emptySet(),
                setOf("chess"));
        assertTrue(mixed.hasDownloads());
        assertTrue(mixed.hasChanges());
        assertFalse(mixed.isUpToDate());
        assertEquals(2, mixed.downloadCount());
        assertEquals(3, mixed.totalRemoteCount());
    }

    @Test public void oracleRefreshOutcomeQueriesAndValueEquality() {
        String h1 = digest(wasm(1));
        String h2 = digest(wasm(2));
        OfflineBundleDiff.RefreshOutcome okA = new OfflineBundleDiff.RefreshOutcome(
                "chess", OfflineBundleDiff.ModuleState.UNCHANGED, h1, h1, null);
        OfflineBundleDiff.RefreshOutcome okB = new OfflineBundleDiff.RefreshOutcome(
                "chess", OfflineBundleDiff.ModuleState.UNCHANGED, h1, h1, null);
        OfflineBundleDiff.RefreshOutcome stale = new OfflineBundleDiff.RefreshOutcome(
                "chess", OfflineBundleDiff.ModuleState.STALE, h1, h2, "timeout");

        assertTrue(okA.isUpToDate());
        assertFalse(okA.hasError());
        assertEquals(okA, okB);
        assertEquals(okA.hashCode(), okB.hashCode());

        assertFalse(stale.isUpToDate());
        assertTrue(stale.hasError());
        assertNotEquals(okA, stale);
    }
}
