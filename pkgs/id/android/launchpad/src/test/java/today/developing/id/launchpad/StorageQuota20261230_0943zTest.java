package today.developing.id.launchpad;

import org.junit.Test;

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
 * Pure JVM unit tests for {@link StorageQuota} snapshot accounting, formatting, and null guards.
 * Refs #11820.
 */
public final class StorageQuota20261230_0943zTest {

    @Test
    public void snapshotClampsNegativesSaturatesOverflowAndSortsAlphabetically() {
        Map<String, Long> input = new HashMap<String, Long>();
        input.put("zeta", 4_000L);
        input.put("alpha", 4_000L);
        input.put("neg", -250L);
        input.put(null, 999L);
        input.put("nullval", null);

        StorageQuota.Snapshot snap = new StorageQuota.Snapshot(input, -50L);
        assertEquals(3, snap.appCount());
        assertFalse(snap.isEmpty());
        assertTrue(snap.containsApp("alpha"));
        assertFalse(snap.containsApp(null));
        assertFalse(snap.containsApp("nullval"));
        assertEquals(4_000L, snap.bytesFor("alpha"));
        assertEquals(0L, snap.bytesFor("neg"));
        assertEquals(0L, snap.bytesFor("missing"));
        assertEquals(0L, snap.bytesFor(null));
        assertEquals(8_000L, snap.totalBundleBytes);
        assertEquals(0L, snap.usableDeviceBytes);
        // Ties break alphabetically ("alpha" < "zeta").
        assertEquals("alpha", snap.largestAppId());

        Map<String, Long> huge = new HashMap<String, Long>();
        huge.put("a", Long.MAX_VALUE - 10L);
        huge.put("b", 500L);
        StorageQuota.Snapshot saturated = new StorageQuota.Snapshot(huge, 1_024L);
        assertEquals(Long.MAX_VALUE, saturated.totalBundleBytes);
        assertTrue(saturated.canFit(0L));
        assertTrue(saturated.canFit(-5L));
        assertTrue(saturated.canFit(1_024L));
        assertFalse(saturated.canFit(1_025L));
    }

    @Test
    public void emptySnapshotAndEqualityContract() {
        StorageQuota.Snapshot empty = StorageQuota.inspect(null, 2_500_000L);
        assertTrue(empty.isEmpty());
        assertEquals(0, empty.appCount());
        assertEquals(0L, empty.totalBundleBytes);
        assertEquals(2_500_000L, empty.usableDeviceBytes);
        assertNull(empty.largestAppId());

        StorageQuota.Snapshot same = new StorageQuota.Snapshot(Collections.<String, Long>emptyMap(), 2_500_000L);
        StorageQuota.Snapshot diff = new StorageQuota.Snapshot(Collections.<String, Long>emptyMap(), 1_000L);
        assertEquals(empty, same);
        assertEquals(empty.hashCode(), same.hashCode());
        assertNotEquals(empty, diff);
        assertTrue(empty.toString().contains("totalBundleBytes=0"));
    }

    @Test
    public void formatBytesUsesDeterministicSiUnits() {
        assertEquals("0 B", StorageQuota.formatBytes(-100L));
        assertEquals("0 B", StorageQuota.formatBytes(0L));
        assertEquals("999 B", StorageQuota.formatBytes(999L));
        assertEquals("1.0 KB", StorageQuota.formatBytes(1_000L));
        assertEquals("1.5 MB", StorageQuota.formatBytes(1_500_000L));
        assertEquals("2.5 GB", StorageQuota.formatBytes(2_500_000_000L));
    }

    @Test
    public void formatHeaderSummaryHandlesPluralizationAndNullSnapshot() {
        assertEquals(
                "Offline: 0 B (0 apps)  \u00b7  0 B free",
                StorageQuota.formatHeaderSummary(null)
        );

        Map<String, Long> one = Collections.singletonMap("notes", 250_000L);
        assertEquals(
                "Offline: 250.0 KB (1 app)  \u00b7  1.0 GB free",
                StorageQuota.formatHeaderSummary(new StorageQuota.Snapshot(one, 1_000_000_000L))
        );

        Map<String, Long> two = new HashMap<String, Long>();
        two.put("notes", 500_000L);
        two.put("calc", 500_000L);
        assertEquals(
                "Offline: 1.0 MB (2 apps)  \u00b7  5.0 MB free",
                StorageQuota.formatHeaderSummary(new StorageQuota.Snapshot(two, 5_000_000L))
        );
    }

    @Test
    public void evictionHelpersFailClosedOnNullStoreOrNullIds() {
        assertFalse(StorageQuota.evictApp(null, "notes"));
        assertEquals(0, StorageQuota.evictAll(null, Arrays.asList("notes", "calc")));
        assertEquals(0, StorageQuota.evictAll(null, null));
        assertEquals(0, StorageQuota.evictApps(null, Arrays.asList("notes")));
    }
}
