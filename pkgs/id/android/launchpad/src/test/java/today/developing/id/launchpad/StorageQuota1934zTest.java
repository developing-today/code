package today.developing.id.launchpad;

import org.junit.Test;

import java.io.File;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.Map;

import static org.junit.Assert.*;

/**
 * Edge-case unit tests for {@link StorageQuota} snapshot normalization,
 * SI formatting, header summaries, and null/fallback guards (Lane B 1934z).
 */
public final class StorageQuota1934zTest {

    @Test
    public void snapshotNormalizesNullsNegativesAndImmutability() {
        Map<String, Long> raw = new LinkedHashMap<String, Long>();
        raw.put("zeta", 3_000L);
        raw.put("alpha", -500L);
        raw.put(null, 999L);
        raw.put("missingVal", null);
        raw.put("beta", 2_500L);

        StorageQuota.Snapshot snapshot = new StorageQuota.Snapshot(raw, -42L);
        assertEquals(3, snapshot.appCount());
        assertFalse(snapshot.isEmpty());
        assertEquals(5_500L, snapshot.totalBundleBytes);
        assertEquals(0L, snapshot.usableDeviceBytes);
        assertEquals(0L, snapshot.bytesFor("alpha"));
        assertEquals(2_500L, snapshot.bytesFor("beta"));
        assertEquals(3_000L, snapshot.bytesFor("zeta"));
        assertEquals(0L, snapshot.bytesFor("unknown"));
        assertEquals(0L, snapshot.bytesFor(null));

        try {
            snapshot.appBytes.put("gamma", 1L);
            fail("Expected UnsupportedOperationException for unmodifiable appBytes map");
        } catch (UnsupportedOperationException expected) {
            // expected
        }

        StorageQuota.Snapshot equivalent = new StorageQuota.Snapshot(snapshot.appBytes, 0L);
        assertEquals(snapshot, equivalent);
        assertEquals(snapshot.hashCode(), equivalent.hashCode());
        assertTrue(snapshot.toString().contains("totalBundleBytes=5500"));
    }

    @Test
    public void inspectEvictAndUsableBytesHandleNullAndNonExistentAncestors() {
        StorageQuota.Snapshot fromNull = StorageQuota.inspect(null, 4_000_000L);
        assertTrue(fromNull.isEmpty());
        assertEquals(0L, fromNull.totalBundleBytes);
        assertEquals(4_000_000L, fromNull.usableDeviceBytes);

        assertFalse(StorageQuota.evictApp(null, "chess"));
        assertFalse(StorageQuota.evictApp(null, "../escape"));

        assertEquals(0L, StorageQuota.usableBytesFor(null));
        File tmpRoot = new File(System.getProperty("java.io.tmpdir", "/tmp"));
        File deepNonExistent = new File(tmpRoot, "launchpad-1934z-nonexistent/child/leaf");
        assertTrue(StorageQuota.usableBytesFor(deepNonExistent) >= 0L);
    }

    @Test
    public void formatBytesUsesDeterministicSiDecimalUnits() {
        assertEquals("0 B", StorageQuota.formatBytes(-100L));
        assertEquals("0 B", StorageQuota.formatBytes(0L));
        assertEquals("1 B", StorageQuota.formatBytes(1L));
        assertEquals("999 B", StorageQuota.formatBytes(999L));
        assertEquals("1.0 KB", StorageQuota.formatBytes(1_000L));
        assertEquals("1.5 KB", StorageQuota.formatBytes(1_500L));
        assertEquals("1.0 MB", StorageQuota.formatBytes(1_000_000L));
        assertEquals("12.3 MB", StorageQuota.formatBytes(12_300_000L));
        assertEquals("1.0 GB", StorageQuota.formatBytes(1_000_000_000L));
        assertEquals("2.5 GB", StorageQuota.formatBytes(2_500_000_000L));
    }

    @Test
    public void formatHeaderSummaryHandlesNullSingularAndPluralCounts() {
        assertEquals("Offline: 0 B (0 apps)  \u00b7  0 B free",
                StorageQuota.formatHeaderSummary(null));

        StorageQuota.Snapshot oneApp = new StorageQuota.Snapshot(
                Collections.singletonMap("chess", 1_500_000L), 2_000_000_000L);
        assertEquals("Offline: 1.5 MB (1 app)  \u00b7  2.0 GB free",
                StorageQuota.formatHeaderSummary(oneApp));

        Map<String, Long> twoAppsMap = new LinkedHashMap<String, Long>();
        twoAppsMap.put("chess", 400_000L);
        twoAppsMap.put("notes", 600_000L);
        StorageQuota.Snapshot twoApps = new StorageQuota.Snapshot(twoAppsMap, 500_000L);
        assertEquals("Offline: 1.0 MB (2 apps)  \u00b7  500.0 KB free",
                StorageQuota.formatHeaderSummary(twoApps));
    }
}
