package today.developing.id.launchpad;

import org.junit.Test;

import java.io.File;
import java.nio.file.Files;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.Map;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotEquals;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/**
 * Pure JVM unit tests for {@link StorageQuota} snapshot accounting, SI formatting,
 * header summaries, and null-safe eviction guards (Refs #20785, #20792).
 */
public final class StorageQuota2132zTest {
    @Test
    public void snapshotClampsNegativesIgnoresNullsAndSaturatesTotal() {
        Map<String, Long> input = new HashMap<String, Long>();
        input.put(null, 500L);
        input.put("ignored-null-val", null);
        input.put("neg-app", -42L);
        input.put("alpha", Long.MAX_VALUE - 10L);
        input.put("beta", 50L);

        StorageQuota.Snapshot snap = new StorageQuota.Snapshot(input, -100L);
        assertEquals(3, snap.appCount());
        assertFalse(snap.isEmpty());
        assertTrue(snap.containsApp("neg-app"));
        assertFalse(snap.containsApp("ignored-null-val"));
        assertFalse(snap.containsApp(null));
        assertEquals(0L, snap.bytesFor("neg-app"));
        assertEquals(0L, snap.bytesFor("missing"));
        assertEquals(0L, snap.bytesFor(null));
        assertEquals(Long.MAX_VALUE, snap.totalBundleBytes);
        assertEquals(0L, snap.usableDeviceBytes);
        assertEquals("alpha", snap.largestAppId());
    }

    @Test
    public void snapshotLargestAppIdBreaksTiesAlphabeticallyAndHandlesEmpty() {
        StorageQuota.Snapshot empty = new StorageQuota.Snapshot(null, 1024L);
        assertTrue(empty.isEmpty());
        assertEquals(0, empty.appCount());
        assertNull(empty.largestAppId());
        assertTrue(empty.canFit(0L));
        assertTrue(empty.canFit(-5L));
        assertTrue(empty.canFit(1024L));
        assertFalse(empty.canFit(1025L));

        Map<String, Long> tied = new HashMap<String, Long>();
        tied.put("zeta", 4096L);
        tied.put("beta", 4096L);
        tied.put("gamma", 2048L);
        StorageQuota.Snapshot snap = new StorageQuota.Snapshot(tied, 8192L);
        assertEquals("beta", snap.largestAppId());
        assertEquals(10240L, snap.totalBundleBytes);

        StorageQuota.Snapshot same = new StorageQuota.Snapshot(tied, 8192L);
        StorageQuota.Snapshot diff = new StorageQuota.Snapshot(tied, 4096L);
        assertEquals(snap, same);
        assertEquals(snap.hashCode(), same.hashCode());
        assertNotEquals(snap, diff);
        assertTrue(snap.toString().contains("totalBundleBytes=10240"));
    }

    @Test
    public void formatBytesAndHeaderSummaryUseDeterministicSiUnits() {
        assertEquals("0 B", StorageQuota.formatBytes(-50L));
        assertEquals("0 B", StorageQuota.formatBytes(0L));
        assertEquals("999 B", StorageQuota.formatBytes(999L));
        assertEquals("1.0 KB", StorageQuota.formatBytes(1_000L));
        assertEquals("2.5 MB", StorageQuota.formatBytes(2_500_000L));
        assertEquals("1.5 GB", StorageQuota.formatBytes(1_500_000_000L));

        assertEquals(
                "Offline: 0 B (0 apps)  \u00b7  0 B free",
                StorageQuota.formatHeaderSummary(null));

        StorageQuota.Snapshot oneApp = new StorageQuota.Snapshot(
                Collections.singletonMap("super", 1_500_000L), 3_000_000_000L);
        assertEquals(
                "Offline: 1.5 MB (1 app)  \u00b7  3.0 GB free",
                StorageQuota.formatHeaderSummary(oneApp));

        Map<String, Long> twoApps = new HashMap<String, Long>();
        twoApps.put("a", 500L);
        twoApps.put("b", 500L);
        StorageQuota.Snapshot twoSnap = new StorageQuota.Snapshot(twoApps, 500_000L);
        assertEquals(
                "Offline: 1.0 KB (2 apps)  \u00b7  500.0 KB free",
                StorageQuota.formatHeaderSummary(twoSnap));
    }

    @Test
    public void nullStoreGuardsAndUsableBytesFallbackFailClosed() throws Exception {
        StorageQuota.Snapshot inspected = StorageQuota.inspect(null, 2048L);
        assertTrue(inspected.isEmpty());
        assertEquals(2048L, inspected.usableDeviceBytes);

        assertFalse(StorageQuota.evictApp(null, "super"));
        assertEquals(0, StorageQuota.evictAll(null, Arrays.asList("super", "other")));
        assertEquals(0, StorageQuota.evictApps(null, Arrays.asList("super", "super")));
        assertEquals(0L, StorageQuota.usableBytesFor(null));

        File tempDir = Files.createTempDirectory("storage-quota-2132z").toFile();
        try {
            File nonexistentChild = new File(tempDir, "nested/not-yet-created");
            long usable = StorageQuota.usableBytesFor(nonexistentChild);
            assertTrue("Expected non-negative usable bytes", usable >= 0L);
        } finally {
            tempDir.delete();
        }
    }
}
