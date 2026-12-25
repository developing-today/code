package today.developing.id.launchpad;

import org.junit.Test;

import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

public final class OfflineBundleRefresh0752zTest {
    private static final String SHA_A = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    private static final String SHA_B = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    private static final String SHA_C = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

    @Test
    public void parseCatalogDigestsPrefersWasmSha256AndFallsBackToSha256() {
        String json = "["
                + "{\"id\":\"chess\",\"wasmSha256\":\"" + SHA_A + "\",\"sha256\":\"" + SHA_B + "\"},"
                + "{\"id\":\"sokoban\",\"sha256\":\"" + SHA_C + "\"}"
                + "]";
        Map<String, String> digests = OfflineBundleRefresh.parseCatalogDigests(json);
        assertEquals(2, digests.size());
        assertEquals(SHA_A, digests.get("chess"));
        assertEquals(SHA_C, digests.get("sokoban"));
    }

    @Test
    public void parseCatalogDigestsFailsClosedOnNullEmptyOrMalformedJson() {
        assertTrue(OfflineBundleRefresh.parseCatalogDigests(null).isEmpty());
        assertTrue(OfflineBundleRefresh.parseCatalogDigests("").isEmpty());
        assertTrue(OfflineBundleRefresh.parseCatalogDigests("{}").isEmpty());
        assertTrue(OfflineBundleRefresh.parseCatalogDigests("[{\"id\":\"chess\"}] trailing").isEmpty());
        assertTrue(OfflineBundleRefresh.parseCatalogDigests("[{\"id\":\"chess\"").isEmpty());
    }

    @Test
    public void filterInstalledDigestsIntersectsValidInstalledAndAllowlistedEntries() {
        Map<String, String> remote = new HashMap<String, String>();
        remote.put("chess", SHA_A);
        remote.put("sokoban", SHA_B);
        remote.put("uninstalled", SHA_C);
        remote.put("bad-digest", "NOT_A_VALID_SHA256");
        remote.put("../evil", SHA_A);

        Set<String> installed = new HashSet<String>(Arrays.asList("chess", "sokoban", "bad-digest", "../evil"));
        Set<String> allowed = new HashSet<String>(Arrays.asList("chess", "uninstalled", "bad-digest", "../evil"));

        Map<String, String> filtered = OfflineBundleRefresh.filterInstalledDigests(remote, installed, allowed);
        assertEquals(Collections.singletonMap("chess", SHA_A), filtered);

        assertTrue(OfflineBundleRefresh.filterInstalledDigests(null, installed, allowed).isEmpty());
        assertTrue(OfflineBundleRefresh.filterInstalledDigests(remote, null, allowed).isEmpty());
        assertTrue(OfflineBundleRefresh.filterInstalledDigests(remote, installed, null).isEmpty());
    }

    @Test
    public void outcomeAggregatorsClassifyFailuresCountsAndSortedIds() {
        List<OfflineBundleDiff.RefreshOutcome> outcomes = Arrays.asList(
                new OfflineBundleDiff.RefreshOutcome("sokoban", OfflineBundleDiff.ModuleState.UNCHANGED, SHA_A, SHA_A, null),
                new OfflineBundleDiff.RefreshOutcome("chess", OfflineBundleDiff.ModuleState.STALE, SHA_A, SHA_B, "timeout"),
                new OfflineBundleDiff.RefreshOutcome("go", OfflineBundleDiff.ModuleState.MISSING, null, SHA_C, "404"),
                null);

        assertTrue(OfflineBundleRefresh.hasFailures(outcomes));
        assertEquals(1, OfflineBundleRefresh.countByState(outcomes, OfflineBundleDiff.ModuleState.UNCHANGED));
        assertEquals(1, OfflineBundleRefresh.countByState(outcomes, OfflineBundleDiff.ModuleState.STALE));
        assertEquals(1, OfflineBundleRefresh.countByState(outcomes, OfflineBundleDiff.ModuleState.MISSING));
        assertEquals(0, OfflineBundleRefresh.countByState(outcomes, OfflineBundleDiff.ModuleState.REMOVED));

        assertEquals(Collections.singleton("chess"),
                OfflineBundleRefresh.idsByState(outcomes, OfflineBundleDiff.ModuleState.STALE));
        assertEquals(Collections.singleton("go"),
                OfflineBundleRefresh.idsByState(outcomes, OfflineBundleDiff.ModuleState.MISSING));

        assertFalse(OfflineBundleRefresh.hasFailures(Collections.<OfflineBundleDiff.RefreshOutcome>emptyList()));
        assertFalse(OfflineBundleRefresh.hasFailures(null));
        assertEquals(0, OfflineBundleRefresh.countByState(outcomes, null));
        assertTrue(OfflineBundleRefresh.idsByState(outcomes, null).isEmpty());
    }

    @Test
    public void nullStoreFailsClosedForPlanAndRefresh() {
        OfflineBundleDiff.RefreshPlan plan = OfflineBundleRefresh.planInstalledRefresh(
                null,
                Collections.singletonMap("chess", SHA_A),
                Collections.singleton("chess"));
        assertTrue(plan.isUpToDate());
        assertEquals(0, plan.downloadCount());

        assertTrue(OfflineBundleRefresh.refreshInstalled(
                null,
                Collections.singletonMap("chess", SHA_A),
                Collections.singleton("chess"),
                null).isEmpty());
    }
}
