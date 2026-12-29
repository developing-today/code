package today.developing.id.launchpad;

import org.junit.Test;

import java.io.ByteArrayInputStream;
import java.io.File;
import java.nio.file.Files;
import java.util.Arrays;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.Map;

import static org.junit.Assert.*;

public final class StorageQuota1730zTest {

    private static byte[] wasm(int payloadLength) {
        byte[] bytes = new byte[8 + payloadLength];
        byte[] header = {0, 0x61, 0x73, 0x6d, 1, 0, 0, 0};
        System.arraycopy(header, 0, bytes, 0, header.length);
        for (int i = 0; i < payloadLength; i++) {
            bytes[8 + i] = (byte) ((i * 17 + 3) & 0xff);
        }
        return bytes;
    }

    @Test
    public void snapshotSaturatesTotalClampsNegativesAndBreaksLargestTiesAlphabetically() {
        Map<String, Long> sizes = new LinkedHashMap<String, Long>();
        sizes.put("zeta", Long.valueOf(500L));
        sizes.put("alpha", Long.valueOf(500L));
        sizes.put("neg", Long.valueOf(-25L));
        sizes.put("null-val", null);

        StorageQuota.Snapshot snap = new StorageQuota.Snapshot(sizes, -10L);
        assertEquals(3, snap.appCount());
        assertEquals(1000L, snap.totalBundleBytes);
        assertEquals(0L, snap.usableDeviceBytes);
        assertEquals(0L, snap.bytesFor("neg"));
        assertTrue(snap.containsApp("alpha"));
        assertFalse(snap.containsApp("null-val"));
        assertFalse(snap.containsApp(null));
        assertEquals("alpha", snap.largestAppId());
        assertTrue(snap.canFit(0L));
        assertTrue(snap.canFit(-5L));
        assertFalse(snap.canFit(1L));

        Map<String, Long> huge = new LinkedHashMap<String, Long>();
        huge.put("a", Long.valueOf(Long.MAX_VALUE - 10L));
        huge.put("b", Long.valueOf(100L));
        StorageQuota.Snapshot saturated = new StorageQuota.Snapshot(huge, 4096L);
        assertEquals(Long.MAX_VALUE, saturated.totalBundleBytes);
        assertTrue(saturated.canFit(4096L));
        assertFalse(saturated.canFit(4097L));
    }

    @Test
    public void snapshotValueEqualityAndEmptyLargestApp() {
        StorageQuota.Snapshot emptyA = new StorageQuota.Snapshot(Collections.<String, Long>emptyMap(), 2048L);
        StorageQuota.Snapshot emptyB = new StorageQuota.Snapshot(null, 2048L);
        assertNull(emptyA.largestAppId());
        assertEquals(emptyA, emptyB);
        assertEquals(emptyA.hashCode(), emptyB.hashCode());
        assertTrue(emptyA.toString().contains("usableDeviceBytes=2048"));
    }

    @Test
    public void evictAllAndEvictAppsDeduplicateAndFailClosedOnInvalidIds() throws Exception {
        File dir = Files.createTempDirectory("storage-quota-1730z").toFile();
        OfflineBundleStore store = new OfflineBundleStore(dir);
        byte[] a = wasm(16);
        byte[] b = wasm(24);
        byte[] c = wasm(32);

        store.installWithDigest("alpha", new ByteArrayInputStream(a), OfflineBundleDiff.sha256Hex(a));
        store.installWithDigest("beta", new ByteArrayInputStream(b), OfflineBundleDiff.sha256Hex(b));
        store.installWithDigest("gamma", new ByteArrayInputStream(c), OfflineBundleDiff.sha256Hex(c));

        assertEquals(0, StorageQuota.evictAll(null, Arrays.asList("alpha")));
        assertEquals(0, StorageQuota.evictAll(store, null));

        int evicted = StorageQuota.evictAll(store, Arrays.asList("alpha", "../evil", null, "missing", "alpha"));
        assertEquals(1, evicted);
        assertFalse(store.isInstalled("alpha"));
        assertTrue(store.isInstalled("beta"));
        assertTrue(store.isInstalled("gamma"));

        int removed = StorageQuota.evictApps(store, Arrays.asList("beta", "beta", "../bad", null, "gamma"));
        assertEquals(2, removed);
        assertFalse(store.isInstalled("beta"));
        assertFalse(store.isInstalled("gamma"));
        assertTrue(StorageQuota.inspect(store, 1000L).isEmpty());
    }

    @Test
    public void formatBytesAndHeaderSummaryCoverDecimalThresholds() {
        assertEquals("0 B", StorageQuota.formatBytes(Long.MIN_VALUE));
        assertEquals("999 B", StorageQuota.formatBytes(999L));
        assertEquals("1.0 KB", StorageQuota.formatBytes(1_000L));
        assertEquals("1.0 MB", StorageQuota.formatBytes(1_000_000L));
        assertEquals("1.0 GB", StorageQuota.formatBytes(1_000_000_000L));

        StorageQuota.Snapshot one = new StorageQuota.Snapshot(
                Collections.singletonMap("super", Long.valueOf(2_500_000L)), 500_000L);
        assertEquals("Offline: 2.5 MB (1 app)  \u00b7  500.0 KB free",
                StorageQuota.formatHeaderSummary(one));
    }
}
