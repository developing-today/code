package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.Map;
import org.junit.Test;

public final class StorageQuota0547zTest {

    @Test
    public void snapshotClampsNegativesSortsDeterministicallyAndBreaksLargestTiesAlphabetically() {
        Map<String, Long> input = new HashMap<String, Long>();
        input.put("zeta", 500L);
        input.put("alpha", 500L);
        input.put("broken", -42L);
        input.put(null, 999L);

        StorageQuota.Snapshot snap = new StorageQuota.Snapshot(input, -10L);
        assertEquals(3, snap.appCount());
        assertEquals(1_000L, snap.totalBundleBytes);
        assertEquals(0L, snap.usableDeviceBytes);
        assertEquals(0L, snap.bytesFor("broken"));
        assertEquals(0L, snap.bytesFor("missing"));
        assertEquals(0L, snap.bytesFor(null));
        assertTrue(snap.containsApp("alpha"));
        assertFalse(snap.containsApp("missing"));
        assertEquals("alpha", snap.largestAppId());
    }

    @Test
    public void snapshotSaturatesTotalBytesAndChecksFitAgainstUsableSpace() {
        Map<String, Long> huge = new HashMap<String, Long>();
        huge.put("a", Long.MAX_VALUE - 5L);
        huge.put("b", 100L);
        StorageQuota.Snapshot snap = new StorageQuota.Snapshot(huge, 1_024L);
        assertEquals(Long.MAX_VALUE, snap.totalBundleBytes);
        assertTrue(snap.canFit(0L));
        assertTrue(snap.canFit(-5L));
        assertTrue(snap.canFit(1_024L));
        assertFalse(snap.canFit(1_025L));
    }

    @Test
    public void formatBytesAndHeaderSummaryUseSiDecimalUnitsAndSingularPluralGrammar() {
        assertEquals("0 B", StorageQuota.formatBytes(-5L));
        assertEquals("0 B", StorageQuota.formatBytes(0L));
        assertEquals("999 B", StorageQuota.formatBytes(999L));
        assertEquals("1.5 KB", StorageQuota.formatBytes(1_500L));
        assertEquals("2.5 MB", StorageQuota.formatBytes(2_500_000L));
        assertEquals("3.0 GB", StorageQuota.formatBytes(3_000_000_000L));

        StorageQuota.Snapshot empty = new StorageQuota.Snapshot(Collections.<String, Long>emptyMap(), 0L);
        assertTrue(empty.isEmpty());
        assertNull(empty.largestAppId());
        assertEquals("Offline: 0 B (0 apps)  \u00b7  0 B free", StorageQuota.formatHeaderSummary(null));

        StorageQuota.Snapshot single = new StorageQuota.Snapshot(
                Collections.singletonMap("super", 2_000_000L), 5_000_000_000L);
        assertEquals("Offline: 2.0 MB (1 app)  \u00b7  5.0 GB free", StorageQuota.formatHeaderSummary(single));
    }

    @Test
    public void nullStoreEvictionAndInspectFailClosedWithoutThrowing() {
        StorageQuota.Snapshot fromNull = StorageQuota.inspect(null, 4_096L);
        assertTrue(fromNull.isEmpty());
        assertEquals(4_096L, fromNull.usableDeviceBytes);

        assertFalse(StorageQuota.evictApp(null, "super"));
        assertEquals(0, StorageQuota.evictAll(null, Arrays.asList("super", "notes")));
        assertEquals(0, StorageQuota.evictApps(null, Arrays.asList("super", "super")));
    }
}
