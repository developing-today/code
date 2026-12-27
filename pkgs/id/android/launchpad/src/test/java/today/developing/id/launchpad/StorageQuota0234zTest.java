package today.developing.id.launchpad;

import org.junit.Test;

import java.util.HashMap;
import java.util.Map;

import static org.junit.Assert.*;

/** Edge-case tests for {@link StorageQuota} Snapshot accounting (Refs #25105). */
public final class StorageQuota0234zTest {

    @Test public void snapshotClampsNullAndNegativeInputsAndHandlesNullStore() {
        StorageQuota.Snapshot fromNullStore = StorageQuota.inspect(null, -500L);
        assertTrue(fromNullStore.isEmpty());
        assertEquals(0, fromNullStore.appCount());
        assertEquals(0L, fromNullStore.totalBundleBytes);
        assertEquals(0L, fromNullStore.usableDeviceBytes);
        assertNull(fromNullStore.largestAppId());
        assertFalse(fromNullStore.containsApp("anything"));
        assertFalse(fromNullStore.containsApp(null));
        assertEquals(0L, fromNullStore.bytesFor(null));
        assertEquals(0L, fromNullStore.bytesFor("missing"));

        Map<String, Long> raw = new HashMap<String, Long>();
        raw.put(null, 100L);
        raw.put("null-val", null);
        raw.put("neg-app", -42L);
        raw.put("real-app", 250L);

        StorageQuota.Snapshot snap = new StorageQuota.Snapshot(raw, 1000L);
        assertEquals(2, snap.appCount());
        assertTrue(snap.containsApp("neg-app"));
        assertEquals(0L, snap.bytesFor("neg-app"));
        assertEquals(250L, snap.bytesFor("real-app"));
        assertEquals(250L, snap.totalBundleBytes);
        assertTrue(snap.canFit(0L));
        assertTrue(snap.canFit(-10L));
        assertTrue(snap.canFit(1000L));
        assertFalse(snap.canFit(1001L));
    }

    @Test public void snapshotSaturatesTotalAndBreaksLargestAppTiesAlphabetically() {
        Map<String, Long> ties = new HashMap<String, Long>();
        ties.put("zeta", 500L);
        ties.put("alpha", 500L);
        ties.put("mid", 250L);
        StorageQuota.Snapshot tieSnap = new StorageQuota.Snapshot(ties, 2000L);
        assertEquals("alpha", tieSnap.largestAppId());
        assertEquals(1250L, tieSnap.totalBundleBytes);

        Map<String, Long> overflow = new HashMap<String, Long>();
        overflow.put("a", Long.MAX_VALUE - 10L);
        overflow.put("b", 50L);
        StorageQuota.Snapshot sat = new StorageQuota.Snapshot(overflow, 100L);
        assertEquals(Long.MAX_VALUE, sat.totalBundleBytes);

        StorageQuota.Snapshot equalCopy = new StorageQuota.Snapshot(ties, 2000L);
        assertEquals(tieSnap, equalCopy);
        assertEquals(tieSnap.hashCode(), equalCopy.hashCode());
        assertTrue(tieSnap.toString().contains("totalBundleBytes=1250"));
    }
}
