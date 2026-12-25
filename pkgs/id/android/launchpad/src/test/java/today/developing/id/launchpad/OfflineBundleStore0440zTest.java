package today.developing.id.launchpad;

import org.junit.Test;

import java.io.ByteArrayInputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.nio.file.Files;
import java.security.MessageDigest;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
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
 * Hardening unit tests for {@link OfflineBundleStore} covering module ID & WASM v1 validation,
 * atomic SHA-256 verified installs, differential {@link OfflineBundleStore#refresh} retention on
 * failures, orphan temp-file pruning, and {@link OfflineBundleStore.Inventory} accounting.
 */
public final class OfflineBundleStore0440zTest {
    private static byte[] wasmBytes(int... tail) {
        byte[] out = new byte[8 + tail.length];
        out[0] = 0;
        out[1] = 0x61;
        out[2] = 0x73;
        out[3] = 0x6d;
        out[4] = 1;
        out[5] = 0;
        out[6] = 0;
        out[7] = 0;
        for (int i = 0; i < tail.length; i++) out[8 + i] = (byte) tail[i];
        return out;
    }

    private static String sha256(byte[] bytes) {
        MessageDigest md = OfflineBundleDiff.newSha256();
        md.update(bytes);
        return OfflineBundleDiff.hex(md.digest());
    }

    private static void deleteTree(File root) {
        if (root == null || !root.exists()) return;
        File[] children = root.listFiles();
        if (children != null) {
            for (File child : children) deleteTree(child);
        }
        root.delete();
    }

    @Test
    public void idValidationHeaderChecksAndAssetPathHelpersEnforceContracts() throws IOException {
        assertTrue(OfflineBundleStore.validId("a"));
        assertTrue(OfflineBundleStore.validId("demo-app-01"));
        assertFalse(OfflineBundleStore.validId(null));
        assertFalse(OfflineBundleStore.validId(""));
        assertFalse(OfflineBundleStore.validId("-leading"));
        assertFalse(OfflineBundleStore.validId("UpperCase"));
        assertFalse(OfflineBundleStore.validId("../escape"));

        assertTrue(OfflineBundleStore.hasWasmHeader(wasmBytes(1, 2)));
        assertFalse(OfflineBundleStore.hasWasmHeader(null));
        assertFalse(OfflineBundleStore.hasWasmHeader(new byte[]{0, 0x61, 0x73}));
        assertFalse(OfflineBundleStore.hasWasmHeader(new byte[]{0, 0x61, 0x73, 0x6d, 2, 0, 0, 0}));

        String validAsset = OfflineAssets.PATH + "apps/demo-app-web.wasm";
        assertEquals("demo-app", OfflineBundleStore.extractModuleIdFromAssetPath(validAsset));
        assertNull(OfflineBundleStore.extractModuleIdFromAssetPath(null));
        assertNull(OfflineBundleStore.extractModuleIdFromAssetPath("other/apps/demo-app-web.wasm"));
        assertNull(OfflineBundleStore.extractModuleIdFromAssetPath(OfflineAssets.PATH + "apps/Bad_Id-web.wasm"));

        assertEquals(Catalog.ORIGIN + "/" + validAsset, OfflineBundleStore.downloadUrl("demo-app").toString());

        try {
            OfflineBundleStore.moduleFileName("../bad");
            fail("Expected IllegalArgumentException for invalid module ID");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("Invalid"));
        }
    }

    @Test
    public void installWithDigestValidatesHeaderChecksumAndManifestSync() throws IOException {
        File tmp = Files.createTempDirectory("offline-store-0440z-install-").toFile();
        try {
            OfflineBundleStore store = new OfflineBundleStore(tmp);
            byte[] v1 = wasmBytes(10, 20, 30);
            String d1 = sha256(v1);

            // Reject invalid digest format before reading stream.
            try {
                store.installWithDigest("calc", new ByteArrayInputStream(v1), "not-a-sha256");
                fail("Expected IllegalArgumentException");
            } catch (IllegalArgumentException expected) {
                assertFalse(store.isInstalled("calc"));
            }

            // Reject checksum mismatch and leave no temp artifacts behind.
            String wrongDigest = d1.startsWith("0") ? "1" + d1.substring(1) : "0" + d1.substring(1);
            try {
                store.installWithDigest("calc", new ByteArrayInputStream(v1), wrongDigest);
                fail("Expected IOException on checksum mismatch");
            } catch (IOException expected) {
                assertTrue(expected.getMessage().contains("checksum"));
                assertFalse(store.isInstalled("calc"));
                assertEquals(0, store.pruneTemporaryFiles());
            }

            // Reject invalid header and truncated stream.
            try {
                store.install("calc", new ByteArrayInputStream(new byte[]{1, 2, 3, 4, 5, 6, 7, 8}));
                fail("Expected IOException on invalid WASM magic");
            } catch (IOException expected) {
                assertTrue(expected.getMessage().contains("Invalid WebAssembly"));
            }

            // Valid digest install populates both file and manifest.
            store.installWithDigest("calc", new ByteArrayInputStream(v1), d1.toUpperCase());
            assertTrue(store.isInstalled("calc"));
            assertEquals(d1, store.readDigests().get("calc"));
            try (InputStream in = store.openAssetPath(OfflineAssets.PATH + "apps/calc-web.wasm")) {
                assertNotNull(in);
                byte[] read = new byte[v1.length];
                assertEquals(v1.length, in.read(read));
                assertArrayEquals(v1, read);
            }

            // Unsigned overwrite removes stale digest entry while keeping installed file.
            byte[] v2 = wasmBytes(99, 98);
            store.install("calc", new ByteArrayInputStream(v2));
            assertTrue(store.isInstalled("calc"));
            assertFalse(store.readDigests().containsKey("calc"));

            assertTrue(store.remove("calc"));
            assertFalse(store.isInstalled("calc"));
            assertFalse(store.remove("../bad"));
        } finally {
            deleteTree(tmp);
        }
    }

    @Test
    public void differentialRefreshPreservesPriorModuleOnFailureAndReportsRemoved() throws IOException {
        File tmp = Files.createTempDirectory("offline-store-0440z-refresh-").toFile();
        try {
            OfflineBundleStore store = new OfflineBundleStore(tmp);
            byte[] keepBytes = wasmBytes(1);
            byte[] staleBytesV1 = wasmBytes(2);
            byte[] staleBytesV2 = wasmBytes(3, 4);
            byte[] removedBytes = wasmBytes(5);
            byte[] freshBytes = wasmBytes(6, 7);

            String keepDigest = sha256(keepBytes);
            String staleV1Digest = sha256(staleBytesV1);
            String staleV2Digest = sha256(staleBytesV2);
            String removedDigest = sha256(removedBytes);
            String freshDigest = sha256(freshBytes);

            store.installWithDigest("keep", new ByteArrayInputStream(keepBytes), keepDigest);
            store.installWithDigest("stale-fail", new ByteArrayInputStream(staleBytesV1), staleV1Digest);
            store.installWithDigest("retired", new ByteArrayInputStream(removedBytes), removedDigest);

            Map<String, String> remote = new TreeMap<String, String>();
            remote.put("keep", keepDigest);
            remote.put("stale-fail", staleV2Digest);
            remote.put("missing-fail", freshDigest);

            Set<String> fetchedIds = new HashSet<String>();
            List<OfflineBundleDiff.RefreshOutcome> outcomes = store.refresh(remote, id -> {
                fetchedIds.add(id);
                throw new IOException("network down for " + id);
            });

            // Unchanged module must never be fetched.
            assertFalse(fetchedIds.contains("keep"));
            assertTrue(fetchedIds.contains("stale-fail"));
            assertTrue(fetchedIds.contains("missing-fail"));

            Map<String, OfflineBundleDiff.RefreshOutcome> byId =
                    new HashMap<String, OfflineBundleDiff.RefreshOutcome>();
            for (OfflineBundleDiff.RefreshOutcome o : outcomes) byId.put(o.id, o);

            assertEquals(OfflineBundleDiff.ModuleState.UNCHANGED, byId.get("keep").state);
            assertEquals(OfflineBundleDiff.ModuleState.STALE, byId.get("stale-fail").state);
            assertEquals(staleV1Digest, byId.get("stale-fail").retainedDigest);
            assertEquals(OfflineBundleDiff.ModuleState.MISSING, byId.get("missing-fail").state);
            assertNull(byId.get("missing-fail").retainedDigest);
            assertEquals(OfflineBundleDiff.ModuleState.REMOVED, byId.get("retired").state);
            // Removed modules are reported, never silently deleted.
            assertTrue(store.isInstalled("retired"));
            assertEquals(staleV1Digest, store.readDigests().get("stale-fail"));
        } finally {
            deleteTree(tmp);
        }
    }

    @Test
    public void pruneTemporaryFilesAndInventoryAccountAccurately() throws IOException {
        File tmp = Files.createTempDirectory("offline-store-0440z-inv-").toFile();
        try {
            OfflineBundleStore store = new OfflineBundleStore(tmp);
            byte[] aBytes = wasmBytes(1, 2, 3, 4);
            store.install("alpha", new ByteArrayInputStream(aBytes));

            File modDir = new File(tmp, "offline-modules");
            File orphanWasm = new File(modDir, "alpha--123.wasm.part");
            File orphanTsv = new File(modDir, "digests--456.tsv.part");
            assertTrue(orphanWasm.createNewFile());
            assertTrue(orphanTsv.createNewFile());

            assertEquals(2, store.cleanupStaleTempFiles());
            assertEquals(0, store.pruneTemporaryFiles());
            assertTrue(store.isInstalled("alpha"));

            OfflineBundleStore.Inventory inv = store.inventory();
            assertFalse(inv.isEmpty());
            assertEquals(1, inv.count());
            assertTrue(inv.contains("alpha"));
            assertEquals(aBytes.length, inv.sizeOf("alpha"));
            assertEquals(0L, inv.sizeOf("missing"));
            assertEquals(aBytes.length, inv.totalBytes);
            assertTrue(inv.hasSufficientSpace(0L));
            assertTrue(inv.hasSufficientSpace(-10L));

            Map<String, Long> mixed = new HashMap<String, Long>();
            mixed.put("ok", 100L);
            mixed.put("neg", -5L);
            mixed.put(null, 50L);
            OfflineBundleStore.Inventory custom = new OfflineBundleStore.Inventory(mixed, 250L);
            assertEquals(1, custom.count());
            assertEquals(100L, custom.totalBytes);
            assertTrue(custom.hasSufficientSpace(250L));
            assertFalse(custom.hasSufficientSpace(251L));
        } finally {
            deleteTree(tmp);
        }
    }
}
