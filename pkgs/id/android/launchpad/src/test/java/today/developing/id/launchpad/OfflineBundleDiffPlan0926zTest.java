package today.developing.id.launchpad;

import org.junit.Test;

import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNull;

public final class OfflineBundleDiffPlan0926zTest {
    private static final String D1 =
            "1111111111111111111111111111111111111111111111111111111111111111";
    private static final String D2 =
            "2222222222222222222222222222222222222222222222222222222222222222";
    private static final String D3 =
            "3333333333333333333333333333333333333333333333333333333333333333";

    @Test
    public void refreshPlanSeparatesMissingFromStaleAndFormatsSummary() {
        Map<String, String> installed = new HashMap<String, String>();
        installed.put("keep", D1);
        installed.put("stale-app", D1);
        installed.put("old-app", D1);

        Map<String, String> remote = new HashMap<String, String>();
        remote.put("keep", D1);
        remote.put("stale-app", D2);
        remote.put("new-app", D3);

        OfflineBundleDiff.RefreshPlan plan = OfflineBundleDiff.plan(installed, remote);
        assertEquals(Collections.singleton("new-app"), plan.missing());
        assertEquals(1, plan.missingCount());
        assertEquals(1, plan.staleCount());
        assertEquals(1, plan.removedCount());
        assertEquals(1, plan.unchangedCount());
        assertEquals("download 2 (1 new, 1 stale), remove 1, keep 1", plan.formatSummary());

        OfflineBundleDiff.RefreshPlan upToDate = OfflineBundleDiff.plan(remote, remote);
        assertEquals(Collections.<String>emptySet(), upToDate.missing());
        assertEquals("up to date (3 modules)", upToDate.formatSummary());

        OfflineBundleDiff.RefreshPlan single = OfflineBundleDiff.plan(
                Collections.singletonMap("keep", D1),
                Collections.singletonMap("keep", D1));
        assertEquals("up to date (1 module)", single.formatSummary());
    }

    @Test
    public void normalizeDigestTrimsAndLowercasesValidHex() {
        String upper = "  ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789  ";
        assertEquals(
                "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789",
                OfflineBundleDiff.normalizeDigest(upper));
        assertNull(OfflineBundleDiff.normalizeDigest(null));
        assertNull(OfflineBundleDiff.normalizeDigest("short"));
        assertNull(OfflineBundleDiff.normalizeDigest("g" + D1.substring(1)));
    }

    @Test
    public void applyOutcomesUpdatesVerifiedModulesDropsRemovedAndIgnoresErrors() {
        Map<String, String> current = new HashMap<String, String>();
        current.put("keep", D1);
        current.put("stale-app", D1);
        current.put("drop-me", D1);

        Set<String> removed = new HashSet<String>(Collections.singletonList("drop-me"));
        OfflineBundleDiff.RefreshOutcome updated = new OfflineBundleDiff.RefreshOutcome(
                "stale-app", OfflineBundleDiff.ModuleState.UNCHANGED, D2, D2, null);
        OfflineBundleDiff.RefreshOutcome failed = new OfflineBundleDiff.RefreshOutcome(
                "new-app", OfflineBundleDiff.ModuleState.UNCHANGED, D3, D3, "network timeout");
        OfflineBundleDiff.RefreshOutcome added = new OfflineBundleDiff.RefreshOutcome(
                "fresh-app", OfflineBundleDiff.ModuleState.UNCHANGED, D3, D3, null);

        Map<String, String> next = OfflineBundleDiff.applyOutcomes(
                current, Arrays.asList(updated, failed, added), removed);

        assertEquals(3, next.size());
        assertEquals(D1, next.get("keep"));
        assertEquals(D2, next.get("stale-app"));
        assertEquals(D3, next.get("fresh-app"));
        assertNull(next.get("drop-me"));
        assertNull(next.get("new-app"));
    }
}
