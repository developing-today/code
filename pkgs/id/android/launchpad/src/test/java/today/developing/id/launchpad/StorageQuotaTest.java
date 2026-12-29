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
import java.util.List;
import java.util.Map;

import static org.junit.Assert.*;

public final class StorageQuotaTest {
    private static byte[] wasm(int payloadLength) {
        byte[] bytes = new byte[8 + payloadLength];
        byte[] header = {0, 0x61, 0x73, 0x6d, 1, 0, 0, 0};
        System.arraycopy(header, 0, bytes, 0, header.length);
        for (int i = 0; i < payloadLength; i++) {
            bytes[8 + i] = (byte) ((i * 31 + payloadLength) & 0xff);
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

    @Test public void oracleInspectComputesExactSortedImmutableAccounting() throws Exception {
        // Oracle: Snapshot matches exact installed .wasm file lengths, total sum, sorted keys, and immutability.
        File files = Files.createTempDirectory("storage-quota-accounting").toFile();
        OfflineBundleStore store = new OfflineBundleStore(files);
        byte[] zeta = wasm(100);
        byte[] alpha = wasm(4);
        byte[] mid = wasm(256);

        store.installWithDigest("zeta", new ByteArrayInputStream(zeta), OfflineBundleDiff.sha256Hex(zeta));
        store.installWithDigest("alpha", new ByteArrayInputStream(alpha), OfflineBundleDiff.sha256Hex(alpha));
        store.installWithDigest("mid-app", new ByteArrayInputStream(mid), OfflineBundleDiff.sha256Hex(mid));

        // Non-module files (such as digests.tsv) and sub-header fragments must not be counted as apps.
        File storeDir = new File(files, "offline-modules");
        Files.write(new File(storeDir, "tiny-web.wasm").toPath(), new byte[]{0, 1, 2});

        long usable = 12_400_000_000L;
        StorageQuota.Snapshot snapshot = StorageQuota.inspect(store, usable);

        assertFalse(snapshot.isEmpty());
        assertEquals(3, snapshot.appCount());
        assertEquals((long) (alpha.length + mid.length + zeta.length), snapshot.totalBundleBytes);
        assertEquals(usable, snapshot.usableDeviceBytes);
        assertEquals((long) alpha.length, snapshot.bytesFor("alpha"));
        assertEquals((long) mid.length, snapshot.bytesFor("mid-app"));
        assertEquals((long) zeta.length, snapshot.bytesFor("zeta"));
        assertEquals(0L, snapshot.bytesFor("missing"));
        assertEquals(0L, snapshot.bytesFor(null));
        assertEquals(Arrays.asList("alpha", "mid-app", "zeta"), new ArrayList<String>(snapshot.appBytes.keySet()));

        try {
            snapshot.appBytes.put("rogue", 1L);
            fail("Expected UnsupportedOperationException for immutable snapshot appBytes");
        } catch (UnsupportedOperationException expected) {
            assertEquals(3, snapshot.appCount());
        }
    }

    @Test public void oracleEvictAppRemovesOnlyTargetModuleAndDigest() throws Exception {
        // Oracle: evicting one app deletes only its .wasm and digest entry; siblings stay byte-identical
        // and the refreshed Snapshot reflects the exact remaining total.
        File files = Files.createTempDirectory("storage-quota-evict").toFile();
        OfflineBundleStore store = new OfflineBundleStore(files);
        byte[] chess = wasm(32);
        byte[] notebook = wasm(64);
        byte[] synth = wasm(16);
        String chessHash = OfflineBundleDiff.sha256Hex(chess);
        String notebookHash = OfflineBundleDiff.sha256Hex(notebook);
        String synthHash = OfflineBundleDiff.sha256Hex(synth);

        store.installWithDigest("chess", new ByteArrayInputStream(chess), chessHash);
        store.installWithDigest("notebook", new ByteArrayInputStream(notebook), notebookHash);
        store.installWithDigest("synth", new ByteArrayInputStream(synth), synthHash);

        StorageQuota.Snapshot before = StorageQuota.inspect(store, 5_000_000_000L);
        assertEquals(3, before.appCount());
        assertEquals((long) (chess.length + notebook.length + synth.length), before.totalBundleBytes);

        assertTrue(StorageQuota.evictApp(store, "notebook"));

        assertFalse(store.isInstalled("notebook"));
        assertTrue(store.isInstalled("chess"));
        assertTrue(store.isInstalled("synth"));
        assertArrayEquals(chess, readAll(store.open("chess")));
        assertArrayEquals(synth, readAll(store.open("synth")));

        Map<String, String> digests = store.readDigests();
        assertFalse(digests.containsKey("notebook"));
        assertEquals(chessHash, digests.get("chess"));
        assertEquals(synthHash, digests.get("synth"));

        File manifest = new File(new File(files, "offline-modules"), OfflineBundleDiff.MANIFEST_FILE);
        String rawManifest = new String(Files.readAllBytes(manifest.toPath()), StandardCharsets.UTF_8);
        assertEquals("chess\t" + chessHash + "\nsynth\t" + synthHash + "\n", rawManifest);

        StorageQuota.Snapshot after = StorageQuota.inspect(store, 5_000_000_000L);
        assertEquals(2, after.appCount());
        assertEquals((long) (chess.length + synth.length), after.totalBundleBytes);
        assertEquals(0L, after.bytesFor("notebook"));
        assertEquals((long) chess.length, after.bytesFor("chess"));
        assertEquals((long) synth.length, after.bytesFor("synth"));
    }

    @Test public void oracleZeroBundleStateAndNullGuards() throws Exception {
        // Oracle: empty store (never created) yields zero bytes, 0 apps, isEmpty() == true,
        // and negative usableBytes clamps to 0.
        File files = Files.createTempDirectory("storage-quota-empty").toFile();
        OfflineBundleStore store = new OfflineBundleStore(files);

        StorageQuota.Snapshot empty = StorageQuota.inspect(store, 12_400_000_000L);
        assertTrue(empty.isEmpty());
        assertEquals(0, empty.appCount());
        assertEquals(0L, empty.totalBundleBytes);
        assertEquals(12_400_000_000L, empty.usableDeviceBytes);
        assertTrue(empty.appBytes.isEmpty());
        assertEquals(0L, empty.bytesFor("chess"));
        assertEquals("Offline: 0 B (0 apps)  \u00b7  12.4 GB free", StorageQuota.formatHeaderSummary(empty));

        StorageQuota.Snapshot clamped = StorageQuota.inspect(null, -42L);
        assertTrue(clamped.isEmpty());
        assertEquals(0L, clamped.totalBundleBytes);
        assertEquals(0L, clamped.usableDeviceBytes);
        assertEquals("Offline: 0 B (0 apps)  \u00b7  0 B free", StorageQuota.formatHeaderSummary(null));
    }

    @Test public void oracleEvictAppRejectsInvalidIdsWithoutDeletingAnything() throws Exception {
        // Oracle: invalid IDs (traversal, empty, null, uppercase) return false and leave installed modules intact.
        File files = Files.createTempDirectory("storage-quota-invalid").toFile();
        OfflineBundleStore store = new OfflineBundleStore(files);
        byte[] chess = wasm(24);
        String chessHash = OfflineBundleDiff.sha256Hex(chess);
        store.installWithDigest("chess", new ByteArrayInputStream(chess), chessHash);

        for (String badId : new String[]{null, "", "../evil", "../chess", "Chess", "a/b", "-bad", "chess?x"}) {
            assertFalse("Expected false for invalid ID: " + badId, StorageQuota.evictApp(store, badId));
        }
        assertFalse(StorageQuota.evictApp(null, "chess"));

        assertTrue(store.isInstalled("chess"));
        assertArrayEquals(chess, readAll(store.open("chess")));
        assertEquals(Collections.singletonMap("chess", chessHash), store.readDigests());
    }

    @Test public void oracleFormatBytesAndHeaderSummaryAreDeterministic() {
        // Oracle: Locale.US SI decimal formatting clamps negatives to 0 B and handles singular vs plural app labels.
        assertEquals("0 B", StorageQuota.formatBytes(-100L));
        assertEquals("0 B", StorageQuota.formatBytes(0L));
        assertEquals("1 B", StorageQuota.formatBytes(1L));
        assertEquals("999 B", StorageQuota.formatBytes(999L));
        assertEquals("1.0 KB", StorageQuota.formatBytes(1_000L));
        assertEquals("1.2 KB", StorageQuota.formatBytes(1_200L));
        assertEquals("4.2 MB", StorageQuota.formatBytes(4_200_000L));
        assertEquals("12.4 GB", StorageQuota.formatBytes(12_400_000_000L));

        StorageQuota.Snapshot zero = new StorageQuota.Snapshot(Collections.<String, Long>emptyMap(), 12_400_000_000L);
        assertEquals("Offline: 0 B (0 apps)  \u00b7  12.4 GB free", StorageQuota.formatHeaderSummary(zero));

        StorageQuota.Snapshot single = new StorageQuota.Snapshot(
                Collections.singletonMap("chess", Long.valueOf(4_200_000L)), 12_400_000_000L);
        assertEquals("Offline: 4.2 MB (1 app)  \u00b7  12.4 GB free", StorageQuota.formatHeaderSummary(single));

        Map<String, Long> multipleMap = new java.util.TreeMap<String, Long>();
        multipleMap.put("a", Long.valueOf(1_000_000L));
        multipleMap.put("b", Long.valueOf(1_500_000L));
        multipleMap.put("c", Long.valueOf(1_700_000L));
        StorageQuota.Snapshot multiple = new StorageQuota.Snapshot(multipleMap, 12_400_000_000L);
        assertEquals("Offline: 4.2 MB (3 apps)  \u00b7  12.4 GB free", StorageQuota.formatHeaderSummary(multiple));
    }

    @Test public void oracleUsableBytesForFallsBackCleanlyOnJvm() {
        // StatFs is unavailable on the JVM. Use a fixed File fallback because
        // other writes can change the runner's free space between observations.
        final long expected = 63_267_004_416L;
        File parent = new File("storage-quota-parent") {
            @Override public boolean exists() { return true; }
            @Override public long getUsableSpace() { return expected; }
        };
        File missingChild = new File(parent, "not-created-yet") {
            @Override public boolean exists() { return false; }
            @Override public File getParentFile() { return parent; }
            @Override public long getUsableSpace() { throw new AssertionError("Used missing directory"); }
        };
        File unavailable = new File("storage-quota-unavailable") {
            @Override public boolean exists() { return true; }
            @Override public long getUsableSpace() { return -1L; }
        };
        assertEquals(expected, StorageQuota.usableBytesFor(parent));
        assertEquals(expected, StorageQuota.usableBytesFor(missingChild));
        assertEquals(0L, StorageQuota.usableBytesFor(unavailable));
        assertEquals(0L, StorageQuota.usableBytesFor(null));
    }
}
