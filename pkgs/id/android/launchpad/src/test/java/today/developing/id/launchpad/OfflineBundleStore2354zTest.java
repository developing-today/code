package today.developing.id.launchpad;

import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

/**
 * Pure-JVM regression suite for {@link OfflineBundleStore} covering module ID and
 * Wasm header guards, digest-verified atomic replacement, inventory accounting,
 * orphaned staging cleanup, and differential refresh state preservation.
 */
public final class OfflineBundleStore2354zTest {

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

    private static byte[] readAll(InputStream in) throws IOException {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buf = new byte[256];
        int n;
        while ((n = in.read(buf)) != -1) {
            out.write(buf, 0, n);
        }
        return out.toByteArray();
    }

    @Test
    public void idAssetPathAndWasmHeaderValidationEnforceStrictBounds() {
        assertTrue(OfflineBundleStore.validId("a"));
        assertTrue(OfflineBundleStore.validId("tide-lines-01"));
        assertFalse(OfflineBundleStore.validId(null));
        assertFalse(OfflineBundleStore.validId(""));
        assertFalse(OfflineBundleStore.validId("-leading-dash"));
        assertFalse(OfflineBundleStore.validId("UpperCase"));
        assertFalse(OfflineBundleStore.validId("a/b"));

        char[] eighty = new char[80];
        java.util.Arrays.fill(eighty, 'a');
        assertTrue(OfflineBundleStore.validId(new String(eighty)));
        assertFalse(OfflineBundleStore.validId(new String(eighty) + "a"));

        assertEquals("chess", OfflineBundleStore.extractModuleIdFromAssetPath(
                OfflineAssets.PATH + "apps/chess-web.wasm"));
        assertNull(OfflineBundleStore.extractModuleIdFromAssetPath(
                OfflineAssets.PATH + "apps/../chess-web.wasm"));
        assertNull(OfflineBundleStore.extractModuleIdFromAssetPath("other/apps/chess-web.wasm"));

        assertTrue(OfflineBundleStore.hasWasmHeader(wasm(1)));
        assertFalse(OfflineBundleStore.hasWasmHeader(null));
        assertFalse(OfflineBundleStore.hasWasmHeader(new byte[]{0, 0x61, 0x73, 0x6d}));
        assertFalse(OfflineBundleStore.hasWasmHeader(new byte[]{0, 0x61, 0x73, 0x6d, 2, 0, 0, 0}));
    }

    @Test
    public void installWithDigestVerifiesChecksumAndPreservesPriorValidModuleOnFailure() throws Exception {
        OfflineBundleStore store = new OfflineBundleStore(tempFolder.newFolder("files"));
        byte[] v1 = wasm(10, 20, 30);
        String digestV1 = OfflineBundleDiff.sha256Hex(v1);

        store.installWithDigest("chess", new ByteArrayInputStream(v1), digestV1);
        assertTrue(store.isInstalled("chess"));
        assertEquals(Collections.singletonMap("chess", digestV1), store.readDigests());

        byte[] v2 = wasm(40, 50, 60, 70);
        String wrongDigest = OfflineBundleDiff.sha256Hex(wasm(99));
        try {
            store.installWithDigest("chess", new ByteArrayInputStream(v2), wrongDigest);
            fail("Expected checksum mismatch IOException");
        } catch (IOException expected) {
            assertTrue(expected.getMessage().contains("checksum"));
        }

        // Prior v1 module and digest must remain intact after failed replacement.
        assertEquals(Collections.singletonMap("chess", digestV1), store.readDigests());
        try (InputStream opened = store.openAssetPath(OfflineAssets.PATH + "apps/chess-web.wasm")) {
            assertNotNull(opened);
            assertArrayEquals(v1, readAll(opened));
        }

        // Reject invalid digest argument upfront.
        try {
            store.installWithDigest("chess", new ByteArrayInputStream(v2), "not-a-digest");
            fail("Expected IllegalArgumentException for malformed digest");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("Invalid SHA-256"));
        }
    }

    @Test
    public void installWithoutDigestClearsStaleManifestEntryAndRejectsCorruptWasm() throws Exception {
        OfflineBundleStore store = new OfflineBundleStore(tempFolder.newFolder("files"));
        byte[] v1 = wasm(1, 2);
        String digestV1 = OfflineBundleDiff.sha256Hex(v1);
        store.installWithDigest("notes", new ByteArrayInputStream(v1), digestV1);
        assertEquals(digestV1, store.readDigests().get("notes"));

        byte[] v2 = wasm(3, 4, 5);
        store.install("notes", new ByteArrayInputStream(v2));
        assertTrue(store.isInstalled("notes"));
        assertFalse(store.readDigests().containsKey("notes"));

        try {
            store.install("bad", new ByteArrayInputStream(new byte[]{1, 2, 3, 4, 5, 6, 7, 8}));
            fail("Expected IOException for invalid Wasm magic");
        } catch (IOException expected) {
            assertFalse(store.isInstalled("bad"));
        }
    }

    @Test
    public void pruneAndCleanupRemoveOnlyStagingTempFiles() throws Exception {
        File root = tempFolder.newFolder("files");
        OfflineBundleStore store = new OfflineBundleStore(root);
        byte[] v1 = wasm(7, 8, 9);
        store.installWithDigest("grid", new ByteArrayInputStream(v1), OfflineBundleDiff.sha256Hex(v1));

        File modulesDir = new File(root, "offline-modules");
        File orphanWasm = new File(modulesDir, "grid--1234.wasm.part");
        File orphanTsv = new File(modulesDir, "digests--5678.tsv.part");
        try (FileOutputStream a = new FileOutputStream(orphanWasm);
             FileOutputStream b = new FileOutputStream(orphanTsv)) {
            a.write(1);
            b.write(2);
        }

        assertEquals(2, store.pruneTemporaryFiles());
        assertFalse(orphanWasm.exists());
        assertFalse(orphanTsv.exists());
        assertTrue(store.isInstalled("grid"));
        assertEquals(1, store.readDigests().size());
        assertEquals(0, store.cleanupStaleTempFiles());
    }

    @Test
    public void refreshReportsUnchangedStaleMissingAndRemovedWithoutDeletingRemoved() throws Exception {
        OfflineBundleStore store = new OfflineBundleStore(tempFolder.newFolder("files"));
        final byte[] keepBytes = wasm(1);
        final byte[] staleOldBytes = wasm(2);
        final byte[] removedBytes = wasm(3);
        final byte[] addedBytes = wasm(4, 5);

        String keepDigest = OfflineBundleDiff.sha256Hex(keepBytes);
        String staleOldDigest = OfflineBundleDiff.sha256Hex(staleOldBytes);
        String staleNewDigest = OfflineBundleDiff.sha256Hex(wasm(22));
        String removedDigest = OfflineBundleDiff.sha256Hex(removedBytes);
        String addedDigest = OfflineBundleDiff.sha256Hex(addedBytes);

        store.installWithDigest("keep", new ByteArrayInputStream(keepBytes), keepDigest);
        store.installWithDigest("stale", new ByteArrayInputStream(staleOldBytes), staleOldDigest);
        store.installWithDigest("old", new ByteArrayInputStream(removedBytes), removedDigest);

        Map<String, String> remote = new TreeMap<String, String>();
        remote.put("keep", keepDigest);
        remote.put("stale", staleNewDigest);
        remote.put("added", addedDigest);

        final Set<String> fetched = new java.util.TreeSet<String>();
        List<OfflineBundleDiff.RefreshOutcome> outcomes = store.refresh(remote, new OfflineBundleStore.ModuleFetcher() {
            @Override
            public InputStream open(String id) throws IOException {
                fetched.add(id);
                if ("stale".equals(id)) {
                    throw new IOException("simulated offline failure");
                }
                if ("added".equals(id)) {
                    return new ByteArrayInputStream(addedBytes);
                }
                throw new AssertionError("Unexpected fetch for " + id);
            }
        });

        assertFalse(fetched.contains("keep"));
        assertTrue(fetched.contains("stale"));
        assertTrue(fetched.contains("added"));

        Map<String, OfflineBundleDiff.RefreshOutcome> byId = new HashMap<String, OfflineBundleDiff.RefreshOutcome>();
        for (OfflineBundleDiff.RefreshOutcome outcome : outcomes) {
            byId.put(outcome.id, outcome);
        }
        assertEquals(OfflineBundleDiff.ModuleState.UNCHANGED, byId.get("keep").state);
        assertEquals(OfflineBundleDiff.ModuleState.UNCHANGED, byId.get("added").state);
        assertEquals(OfflineBundleDiff.ModuleState.STALE, byId.get("stale").state);
        assertEquals(staleOldDigest, byId.get("stale").retainedDigest);
        assertEquals(OfflineBundleDiff.ModuleState.REMOVED, byId.get("old").state);
        assertTrue(store.isInstalled("old"));
        assertTrue(store.isInstalled("added"));
    }

    @Test
    public void inventoryFiltersInvalidEntriesAndChecksUsableSpace() {
        Map<String, Long> raw = new HashMap<String, Long>();
        raw.put("chess", 1024L);
        raw.put("bad-negative", -5L);
        raw.put(null, 100L);
        raw.put("null-val", null);

        OfflineBundleStore.Inventory inv = new OfflineBundleStore.Inventory(raw, 2048L);
        assertFalse(inv.isEmpty());
        assertEquals(1, inv.count());
        assertTrue(inv.contains("chess"));
        assertFalse(inv.contains("bad-negative"));
        assertEquals(1024L, inv.sizeOf("chess"));
        assertEquals(0L, inv.sizeOf("missing"));
        assertEquals(1024L, inv.totalBytes);
        assertTrue(inv.hasSufficientSpace(0L));
        assertTrue(inv.hasSufficientSpace(2048L));
        assertFalse(inv.hasSufficientSpace(2049L));

        OfflineBundleStore.Inventory negativeSpace = new OfflineBundleStore.Inventory(null, -100L);
        assertTrue(negativeSpace.isEmpty());
        assertEquals(0L, negativeSpace.usableBytes);
    }
}
