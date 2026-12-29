package today.developing.id.launchpad;

import java.util.Collections;
import java.util.HashMap;
import java.util.Map;
import org.junit.Test;

import static org.junit.Assert.*;

public final class LaunchpadContract1142zTest {
    @Test public void superBackConstantsAndSingleFireGenerationsHold() {
        assertEquals(400L, SuperBack.TIMEOUT_MS);
        assertTrue(SuperBack.CHECK_SCRIPT.contains("idSuperHandleBack"));

        SuperBack back = new SuperBack();
        assertFalse(back.hasPending());
        long g1 = back.nextGeneration();
        long g2 = back.nextGeneration();
        assertTrue(back.hasPending());
        assertFalse(back.complete(g1));
        assertTrue(back.complete(g2));
        assertFalse(back.complete(g2));
        assertFalse(back.hasPending());

        long g3 = back.nextGeneration();
        back.cancel();
        assertFalse(back.hasPending());
        assertFalse(back.complete(g3));
    }

    @Test public void storageQuotaSnapshotClampsNegativesAndBreaksTiesAlphabetically() {
        StorageQuota.Snapshot empty = new StorageQuota.Snapshot(Collections.<String, Long>emptyMap(), -50L);
        assertTrue(empty.isEmpty());
        assertEquals(0, empty.appCount());
        assertEquals(0L, empty.totalBundleBytes);
        assertEquals(0L, empty.usableDeviceBytes);
        assertNull(empty.largestAppId());
        assertFalse(empty.containsApp("super"));
        assertEquals(0L, empty.bytesFor("super"));
        assertTrue(empty.canFit(0L));
        assertFalse(empty.canFit(1L));

        Map<String, Long> sizes = new HashMap<String, Long>();
        sizes.put("zeta", 4096L);
        sizes.put("alpha", 4096L);
        sizes.put("broken", -128L);
        sizes.put(null, 9999L);

        StorageQuota.Snapshot snap = new StorageQuota.Snapshot(sizes, 8192L);
        assertFalse(snap.isEmpty());
        assertEquals(3, snap.appCount());
        assertEquals(8192L, snap.totalBundleBytes);
        assertEquals(0L, snap.bytesFor("broken"));
        assertEquals("alpha", snap.largestAppId());
        assertTrue(snap.containsApp("zeta"));
        assertTrue(snap.canFit(8192L));
        assertFalse(snap.canFit(8193L));
    }
}
