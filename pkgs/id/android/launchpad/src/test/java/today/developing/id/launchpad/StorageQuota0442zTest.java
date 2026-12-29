package today.developing.id.launchpad;

import org.junit.Test;

import java.io.File;
import java.util.Arrays;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.Map;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/** Pure JVM host unit tests for {@link StorageQuota} accounting, formatting, and null-safe eviction (Refs #5199). */
public final class StorageQuota0442zTest {

    @Test
    public void snapshotClampsNegativeValuesSaturatesOverflowAndSortsAlphabetically() {
        Map<String, Long> input = new LinkedHashMap<String, Long>();
        input.put("zeta", Long.valueOf(500L));
        input.put("alpha", Long.valueOf(500L));
        input.put("neg", Long.valueOf(-42L));
        input.put("nullVal", null);
        input.put(null, Long.valueOf(100L));

        StorageQuota.Snapshot snap = new StorageQuota.Snapshot(input, -100L);
        assertEquals(3, snap.appCount());
        assertFalse(snap.isEmpty());
        assertEquals(1000L, snap.totalBundleBytes);
        assertEquals(0L, snap.usableDeviceBytes);
        assertEquals(500L, snap.bytesFor("alpha"));
        assertEquals(0L, snap.bytesFor("neg"));
        assertEquals(0L, snap.bytesFor("missing"));
        assertEquals(0L, snap.bytesFor(null));
        assertTrue(snap.containsApp("zeta"));
        assertFalse(snap.containsApp(null));
        // Ties break alphabetically via TreeMap ordering.
        assertEquals("alpha", snap.largestAppId());
        assertTrue(snap.canFit(0L));
        assertTrue(snap.canFit(-5L));
        assertFalse(snap.canFit(1L));

        Map<String, Long> huge = new LinkedHashMap<String, Long>();
        huge.put("a", Long.valueOf(Long.MAX_VALUE - 10L));
        huge.put("b", Long.valueOf(100L));
        StorageQuota.Snapshot saturated = new StorageQuota.Snapshot(huge, 1024L);
        assertEquals(Long.MAX_VALUE, saturated.totalBundleBytes);
        assertTrue(saturated.canFit(1024L));
        assertFalse(saturated.canFit(1025L));
    }

    @Test
    public void formatBytesAndHeaderSummaryUseDeterministicSiUnits() {
        assertEquals("0 B", StorageQuota.formatBytes(-10L));
        assertEquals("0 B", StorageQuota.formatBytes(0L));
        assertEquals("999 B", StorageQuota.formatBytes(999L));
        assertEquals("1.0 KB", StorageQuota.formatBytes(1_000L));
        assertEquals("1.5 MB", StorageQuota.formatBytes(1_500_000L));
        assertEquals("2.5 GB", StorageQuota.formatBytes(2_500_000_000L));

        assertEquals(
                "Offline: 0 B (0 apps)  \u00b7  0 B free",
                StorageQuota.formatHeaderSummary(null));

        StorageQuota.Snapshot single = new StorageQuota.Snapshot(
                Collections.singletonMap("snake", Long.valueOf(2_000_000L)),
                5_000_000_000L);
        assertEquals(
                "Offline: 2.0 MB (1 app)  \u00b7  5.0 GB free",
                StorageQuota.formatHeaderSummary(single));
    }

    @Test
    public void nullStoreInspectEvictAndUsableBytesFailClosedSafely() {
        StorageQuota.Snapshot empty = StorageQuota.inspect(null, 4096L);
        assertTrue(empty.isEmpty());
        assertNull(empty.largestAppId());
        assertEquals(4096L, empty.usableDeviceBytes);

        assertFalse(StorageQuota.evictApp(null, "snake"));
        assertEquals(0, StorageQuota.evictAll(null, Arrays.asList("snake", "../bad")));
        assertEquals(0, StorageQuota.evictApps(null, Arrays.asList("snake", "snake")));
        assertEquals(0L, StorageQuota.usableBytesFor(null));

        File tmp = new File(System.getProperty("java.io.tmpdir", "/tmp"));
        File nonExistentChild = new File(tmp, "storage-quota-0442z-missing-dir/nested");
        assertTrue(StorageQuota.usableBytesFor(nonExistentChild) >= 0L);
    }
}
