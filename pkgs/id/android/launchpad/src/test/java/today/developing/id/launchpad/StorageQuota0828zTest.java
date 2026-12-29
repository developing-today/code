package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import java.io.File;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.Map;
import org.junit.Test;

/** Edge-case regression tests for {@link StorageQuota}. Refs #20785, #20792. */
public final class StorageQuota0828zTest {

    @Test
    public void snapshotClampsNegativesSaturatesTotalsAndBreaksTiesAlphabetically() {
        Map<String, Long> sizes = new HashMap<String, Long>();
        sizes.put("zeta", Long.valueOf(500L));
        sizes.put("alpha", Long.valueOf(500L));
        sizes.put("neg", Long.valueOf(-42L));

        StorageQuota.Snapshot snap = new StorageQuota.Snapshot(sizes, -10L);
        assertEquals(3, snap.appCount());
        assertEquals(1_000L, snap.totalBundleBytes);
        assertEquals(0L, snap.usableDeviceBytes);
        assertEquals(0L, snap.bytesFor("neg"));
        assertEquals(0L, snap.bytesFor("missing"));
        assertEquals(0L, snap.bytesFor(null));
        assertTrue(snap.containsApp("alpha"));
        assertFalse(snap.containsApp(null));
        assertEquals("alpha", snap.largestAppId());
        assertTrue(snap.canFit(0L));
        assertTrue(snap.canFit(-5L));
        assertFalse(snap.canFit(1L));

        Map<String, Long> huge = new HashMap<String, Long>();
        huge.put("a", Long.valueOf(Long.MAX_VALUE - 10L));
        huge.put("b", Long.valueOf(100L));
        StorageQuota.Snapshot saturated = new StorageQuota.Snapshot(huge, 2_000L);
        assertEquals(Long.MAX_VALUE, saturated.totalBundleBytes);
        assertTrue(saturated.canFit(2_000L));
        assertFalse(saturated.canFit(2_001L));
    }

    @Test
    public void formatBytesAndHeaderSummaryUseDeterministicSiUnitsAndPluralization() {
        assertEquals("0 B", StorageQuota.formatBytes(-1L));
        assertEquals("0 B", StorageQuota.formatBytes(0L));
        assertEquals("999 B", StorageQuota.formatBytes(999L));
        assertEquals("1.0 KB", StorageQuota.formatBytes(1_000L));
        assertEquals("1.5 MB", StorageQuota.formatBytes(1_500_000L));
        assertEquals("2.0 GB", StorageQuota.formatBytes(2_000_000_000L));

        StorageQuota.Snapshot one = new StorageQuota.Snapshot(
                Collections.singletonMap("tetris", Long.valueOf(2_500_000L)), 4_000_000_000L);
        assertEquals("Offline: 2.5 MB (1 app)  \u00b7  4.0 GB free",
                StorageQuota.formatHeaderSummary(one));

        assertEquals("Offline: 0 B (0 apps)  \u00b7  0 B free",
                StorageQuota.formatHeaderSummary(null));
    }

    @Test
    public void nullStoresAndMissingPathsFailClosedWithoutThrowing() {
        StorageQuota.Snapshot empty = StorageQuota.inspect(null, 512L);
        assertTrue(empty.isEmpty());
        assertNull(empty.largestAppId());
        assertEquals(512L, empty.usableDeviceBytes);

        assertFalse(StorageQuota.evictApp(null, "tetris"));
        assertEquals(0, StorageQuota.evictAll(null, Arrays.asList("tetris", "chess")));
        assertEquals(0, StorageQuota.evictApps(null, Arrays.asList("tetris", "tetris")));
        assertEquals(0L, StorageQuota.usableBytesFor(null));

        File nestedMissing = new File(System.getProperty("java.io.tmpdir"), "nonexistent_0828z_child/deep");
        assertTrue(StorageQuota.usableBytesFor(nestedMissing) >= 0L);
    }
}
