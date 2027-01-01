package today.developing.id.launchpad;

import org.junit.Test;

import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.Map;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/**
 * Pure-JDK unit tests for {@link StorageQuota} snapshot accounting, SI byte
 * formatting, header summaries, and null-safe eviction helpers. Refs #788.
 */
public final class StorageQuota20261230_0340zTest {

    @Test
    public void snapshotClampsNegativesSaturatesTotalsAndBreaksLargestTieAlphabetically() {
        Map<String, Long> input = new HashMap<String, Long>();
        input.put("zeta-app", 2_500_000L);
        input.put("alpha-app", 2_500_000L);
        input.put("neg-app", -500L);
        input.put(null, 999L);
        input.put("null-size", null);

        StorageQuota.Snapshot snap = new StorageQuota.Snapshot(input, 10_000_000L);
        assertEquals(3, snap.appCount());
        assertFalse(snap.isEmpty());
        assertTrue(snap.containsApp("alpha-app"));
        assertFalse(snap.containsApp("null-size"));
        assertFalse(snap.containsApp(null));
        assertEquals(0L, snap.bytesFor("neg-app"));
        assertEquals(0L, snap.bytesFor("missing"));
        assertEquals(0L, snap.bytesFor(null));
        assertEquals(5_000_000L, snap.totalBundleBytes);
        assertEquals(10_000_000L, snap.usableDeviceBytes);
        assertEquals("alpha-app", snap.largestAppId());
        assertTrue(snap.canFit(0L));
        assertTrue(snap.canFit(10_000_000L));
        assertFalse(snap.canFit(10_000_001L));

        Map<String, Long> overflow = new HashMap<String, Long>();
        overflow.put("a", Long.MAX_VALUE - 10L);
        overflow.put("b", 100L);
        StorageQuota.Snapshot saturated = new StorageQuota.Snapshot(overflow, -42L);
        assertEquals(Long.MAX_VALUE, saturated.totalBundleBytes);
        assertEquals(0L, saturated.usableDeviceBytes);
    }

    @Test
    public void formatBytesUsesDeterministicSiUnits() {
        assertEquals("0 B", StorageQuota.formatBytes(-10L));
        assertEquals("0 B", StorageQuota.formatBytes(0L));
        assertEquals("999 B", StorageQuota.formatBytes(999L));
        assertEquals("1.0 KB", StorageQuota.formatBytes(1_000L));
        assertEquals("1.5 MB", StorageQuota.formatBytes(1_500_000L));
        assertEquals("2.5 GB", StorageQuota.formatBytes(2_500_000_000L));
    }

    @Test
    public void formatHeaderSummaryHandlesSingularPluralAndNullSnapshots() {
        StorageQuota.Snapshot empty = StorageQuota.inspect(null, 500_000L);
        assertTrue(empty.isEmpty());
        assertNull(empty.largestAppId());
        assertEquals("Offline: 0 B (0 apps)  \u00b7  500.0 KB free",
                StorageQuota.formatHeaderSummary(empty));
        assertEquals("Offline: 0 B (0 apps)  \u00b7  0 B free",
                StorageQuota.formatHeaderSummary(null));

        StorageQuota.Snapshot single = new StorageQuota.Snapshot(
                Collections.singletonMap("notes", 1_200_000L), 4_000_000_000L);
        assertEquals("Offline: 1.2 MB (1 app)  \u00b7  4.0 GB free",
                StorageQuota.formatHeaderSummary(single));
    }

    @Test
    public void nullStoreEvictionHelpersFailClosedWithoutThrowing() {
        assertFalse(StorageQuota.evictApp(null, "notes"));
        assertEquals(0, StorageQuota.evictAll(null, Arrays.asList("notes", "chat")));
        assertEquals(0, StorageQuota.evictApps(null, Arrays.asList("notes", "notes")));
    }
}
