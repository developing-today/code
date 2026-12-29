package today.developing.id.launchpad;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.URL;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;

/** Unit tests for {@link OfflineBundleStore} (Lane B 1839z). */
public final class OfflineBundleStore1839zTest {
    @Rule
    public final TemporaryFolder tempFolder = new TemporaryFolder();

    private static byte[] validWasm(byte... payload) {
        byte[] out = new byte[8 + payload.length];
        out[0] = 0x00;
        out[1] = 0x61;
        out[2] = 0x73;
        out[3] = 0x6d;
        out[4] = 0x01;
        out[5] = 0x00;
        out[6] = 0x00;
        out[7] = 0x00;
        System.arraycopy(payload, 0, out, 8, payload.length);
        return out;
    }

    private static String sha256Hex(byte[] bytes) throws Exception {
        MessageDigest digest = MessageDigest.getInstance("SHA-256");
        byte[] hash = digest.digest(bytes);
        StringBuilder sb = new StringBuilder(hash.length * 2);
        for (byte b : hash) {
            sb.append(String.format(Locale.ROOT, "%02x", b & 0xff));
        }
        return sb.toString();
    }

    private static byte[] readAll(InputStream input) throws IOException {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buf = new byte[1024];
        int n;
        while ((n = input.read(buf)) != -1) {
            out.write(buf, 0, n);
        }
        return out.toByteArray();
    }

    @Test
    public void idValidationAndAssetPathExtraction() throws Exception {
        assertTrue(OfflineBundleStore.validId("a"));
        assertTrue(OfflineBundleStore.validId("todo-app-2"));
        assertFalse(OfflineBundleStore.validId(null));
        assertFalse(OfflineBundleStore.validId(""));
        assertFalse(OfflineBundleStore.validId("-leading-dash"));
        assertFalse(OfflineBundleStore.validId("UpperCase"));
        assertFalse(OfflineBundleStore.validId("has/slash"));

        assertEquals("notes-web.wasm", OfflineBundleStore.moduleFileName("notes"));
        try {
            OfflineBundleStore.moduleFileName("../escape");
            fail("Expected IllegalArgumentException for invalid module ID");
        } catch (IllegalArgumentException expected) {
            // expected
        }

        String validAsset = OfflineAssets.PATH + "apps/notes-web.wasm";
        assertEquals("notes", OfflineBundleStore.extractModuleIdFromAssetPath(validAsset));
        assertNull(OfflineBundleStore.extractModuleIdFromAssetPath(null));
        assertNull(OfflineBundleStore.extractModuleIdFromAssetPath("other/apps/notes-web.wasm"));
        assertNull(OfflineBundleStore.extractModuleIdFromAssetPath(OfflineAssets.PATH + "apps/Bad-web.wasm"));
        assertNull(OfflineBundleStore.extractModuleIdFromAssetPath(OfflineAssets.PATH + "apps/notes.wasm"));

        URL url = OfflineBundleStore.downloadUrl("notes");
        assertTrue(url.toString().endsWith("/" + OfflineAssets.PATH + "apps/notes-web.wasm"));
    }

    @Test
    public void wasmHeaderDetectionRejectsShortOrWrongMagic() {
        assertTrue(OfflineBundleStore.hasWasmHeader(validWasm()));
        assertTrue(OfflineBundleStore.hasWasmHeader(validWasm((byte) 1, (byte) 2)));
        assertFalse(OfflineBundleStore.hasWasmHeader(null));
        assertFalse(OfflineBundleStore.hasWasmHeader(new byte[] {0, 0x61, 0x73, 0x6d}));
        assertFalse(OfflineBundleStore.hasWasmHeader(new byte[] {0, 0x61, 0x73, 0x6d, 2, 0, 0, 0}));
    }

    @Test
    public void installOpenAndRemoveLifecycle() throws Exception {
        OfflineBundleStore store = new OfflineBundleStore(tempFolder.newFolder("files"));
        byte[] moduleBytes = validWasm((byte) 0x0a, (byte) 0x0b, (byte) 0x0c);
        String digest = sha256Hex(moduleBytes);

        assertFalse(store.isInstalled("calc"));
        assertTrue(store.installedIds().isEmpty());
        assertNull(store.open("calc"));

        store.installWithDigest("calc", new ByteArrayInputStream(moduleBytes), digest);
        assertTrue(store.isInstalled("calc"));
        Set<String> ids = store.installedIds();
        assertEquals(1, ids.size());
        assertTrue(ids.contains("calc"));
        assertEquals(digest, store.readDigests().get("calc"));

        try (InputStream opened = store.open("calc")) {
            assertNotNull(opened);
            assertArrayEquals(moduleBytes, readAll(opened));
        }
        try (InputStream byAsset = store.openAssetPath(OfflineAssets.PATH + "apps/calc-web.wasm")) {
            assertNotNull(byAsset);
            assertArrayEquals(moduleBytes, readAll(byAsset));
        }

        // Plain install without digest clears the previous digest entry.
        byte[] updatedBytes = validWasm((byte) 0x11, (byte) 0x22);
        store.install("calc", new ByteArrayInputStream(updatedBytes));
        assertFalse(store.readDigests().containsKey("calc"));

        assertFalse(store.remove("INVALID_ID"));
        assertTrue(store.remove("calc"));
        assertFalse(store.isInstalled("calc"));
        assertTrue(store.installedIds().isEmpty());
    }

    @Test
    public void installRejectsInvalidStreamsAndChecksumMismatch() throws Exception {
        OfflineBundleStore store = new OfflineBundleStore(tempFolder.newFolder("files-err"));
        byte[] good = validWasm((byte) 0x42);
        String goodDigest = sha256Hex(good);
        String wrongDigest = sha256Hex(validWasm((byte) 0x99));

        try {
            store.install("app1", null);
            fail("Expected IOException for null stream");
        } catch (IOException expected) {
            // expected
        }

        try {
            store.install("app1", new ByteArrayInputStream(new byte[] {1, 2, 3, 4, 5, 6, 7, 8}));
            fail("Expected IOException for bad magic");
        } catch (IOException expected) {
            // expected
        }

        try {
            store.install("app1", new ByteArrayInputStream(new byte[] {0, 0x61, 0x73}));
            fail("Expected IOException for incomplete header");
        } catch (IOException expected) {
            // expected
        }

        try {
            store.installWithDigest("app1", new ByteArrayInputStream(good), "not-a-sha256");
            fail("Expected IllegalArgumentException for malformed digest");
        } catch (IllegalArgumentException expected) {
            // expected
        }

        try {
            store.installWithDigest("app1", new ByteArrayInputStream(good), wrongDigest);
            fail("Expected IOException for checksum mismatch");
        } catch (IOException expected) {
            // expected
        }
        assertFalse(store.isInstalled("app1"));

        // The remote manifest and install boundary both require canonical lowercase.
        String upper = goodDigest.toUpperCase(Locale.ROOT);
        try {
            store.installWithDigest("app1", new ByteArrayInputStream(good), upper);
            fail("Expected rejection of a noncanonical digest");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("SHA-256"));
        }
        assertFalse(store.isInstalled("app1"));
        assertFalse(store.readDigests().containsKey("app1"));

        store.installWithDigest("app1", new ByteArrayInputStream(good), goodDigest);
        assertEquals(goodDigest, store.readDigests().get("app1"));
        try (InputStream opened = store.open("app1")) {
            assertArrayEquals(good, readAll(opened));
        }
    }

    @Test
    public void refreshSkipsUnchangedPreservesStaleAndKeepsRemovedOnDisk() throws Exception {
        OfflineBundleStore store = new OfflineBundleStore(tempFolder.newFolder("files-refresh"));
        final byte[] stayBytes = validWasm((byte) 1);
        final byte[] updateOldBytes = validWasm((byte) 2);
        final byte[] updateNewBytes = validWasm((byte) 3);
        final byte[] removedBytes = validWasm((byte) 4);
        final byte[] addedBytes = validWasm((byte) 5);

        String stayDigest = sha256Hex(stayBytes);
        String updateOldDigest = sha256Hex(updateOldBytes);
        String updateNewDigest = sha256Hex(updateNewBytes);
        String removedDigest = sha256Hex(removedBytes);
        String addedDigest = sha256Hex(addedBytes);

        store.installWithDigest("stay", new ByteArrayInputStream(stayBytes), stayDigest);
        store.installWithDigest("stale-fail", new ByteArrayInputStream(updateOldBytes), updateOldDigest);
        store.installWithDigest("gone", new ByteArrayInputStream(removedBytes), removedDigest);

        Map<String, String> remote = new TreeMap<String, String>();
        remote.put("stay", stayDigest);
        remote.put("stale-fail", updateNewDigest);
        remote.put("added", addedDigest);

        OfflineBundleDiff.RefreshPlan plan = store.planRefresh(remote);
        assertTrue(plan.unchanged.contains("stay"));
        assertTrue(plan.toDownload.contains("stale-fail"));
        assertTrue(plan.toDownload.contains("added"));
        assertTrue(plan.removed.contains("gone"));

        final List<String> fetchedIds = new ArrayList<String>();
        List<OfflineBundleDiff.RefreshOutcome> outcomes = store.refresh(
                remote,
                new OfflineBundleStore.ModuleFetcher() {
                    @Override
                    public InputStream open(String id) throws IOException {
                        fetchedIds.add(id);
                        if ("added".equals(id)) {
                            return new ByteArrayInputStream(addedBytes);
                        }
                        throw new IOException("simulated network error");
                    }
                });

        assertEquals(4, outcomes.size());
        assertFalse("Unchanged module must never be fetched", fetchedIds.contains("stay"));
        assertTrue(fetchedIds.contains("added"));
        assertTrue(fetchedIds.contains("stale-fail"));

        // Added module is installed; stale-fail retains prior bytes & digest; gone stays on disk.
        assertTrue(store.isInstalled("added"));
        assertEquals(updateOldDigest, store.readDigests().get("stale-fail"));
        assertTrue(store.isInstalled("gone"));
    }

    @Test
    public void refreshRejectsNullArguments() throws Exception {
        OfflineBundleStore store = new OfflineBundleStore(tempFolder.newFolder("files-null"));
        try {
            store.refresh(null, new OfflineBundleStore.ModuleFetcher() {
                @Override
                public InputStream open(String id) {
                    return null;
                }
            });
            fail("Expected IllegalArgumentException for null remoteDigests");
        } catch (IllegalArgumentException expected) {
            // expected
        }
        try {
            store.refresh(Collections.<String, String>emptyMap(), null);
            fail("Expected IllegalArgumentException for null fetcher");
        } catch (IllegalArgumentException expected) {
            // expected
        }
    }

    @Test
    public void pruneTemporaryFilesAndInventoryAccounting() throws Exception {
        File filesRoot = tempFolder.newFolder("files-inv");
        OfflineBundleStore store = new OfflineBundleStore(filesRoot);
        byte[] alpha = validWasm((byte) 1, (byte) 2, (byte) 3, (byte) 4);
        store.install("alpha", new ByteArrayInputStream(alpha));

        File storeDir = new File(filesRoot, "offline-modules");
        File orphanWasm = new File(storeDir, "alpha--123.wasm.part");
        File orphanTsv = new File(storeDir, "digests--456.tsv.part");
        try (FileOutputStream out = new FileOutputStream(orphanWasm)) {
            out.write(1);
        }
        try (FileOutputStream out = new FileOutputStream(orphanTsv)) {
            out.write(2);
        }

        assertEquals(2, store.pruneTemporaryFiles());
        assertFalse(orphanWasm.exists());
        assertFalse(orphanTsv.exists());
        assertEquals(0, store.cleanupStaleTempFiles());
        assertTrue(store.isInstalled("alpha"));

        OfflineBundleStore.Inventory inv = store.inventory();
        assertFalse(inv.isEmpty());
        assertEquals(1, inv.count());
        assertTrue(inv.contains("alpha"));
        assertFalse(inv.contains(null));
        assertEquals(alpha.length, inv.sizeOf("alpha"));
        assertEquals(0L, inv.sizeOf("missing"));
        assertEquals(alpha.length, inv.totalBytes);
        assertTrue(inv.hasSufficientSpace(0L));

        Map<String, Long> synthetic = new HashMap<String, Long>();
        synthetic.put("ok", 100L);
        synthetic.put("neg", -5L);
        synthetic.put(null, 50L);
        OfflineBundleStore.Inventory filtered = new OfflineBundleStore.Inventory(synthetic, -10L);
        assertEquals(1, filtered.count());
        assertEquals(100L, filtered.totalBytes);
        assertEquals(0L, filtered.usableBytes);
        assertFalse(filtered.hasSufficientSpace(1L));
        assertTrue(filtered.hasSufficientSpace(-1L));
    }
}
