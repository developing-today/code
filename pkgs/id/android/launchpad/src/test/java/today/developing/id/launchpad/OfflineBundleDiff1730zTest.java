package today.developing.id.launchpad;

import org.junit.Test;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.Map;
import java.util.Set;

import static org.junit.Assert.*;

public final class OfflineBundleDiff1730zTest {

    private static String hash(String label) {
        return OfflineBundleDiff.sha256Hex(label.getBytes(StandardCharsets.UTF_8));
    }

    @Test
    public void digestValidationNormalizationAndConstantTimeEquality() {
        String digest = hash("module-v1");
        assertTrue(OfflineBundleDiff.isValidDigest(digest));
        assertFalse(OfflineBundleDiff.isValidDigest(digest.toUpperCase(java.util.Locale.ROOT)));
        assertEquals(digest, OfflineBundleDiff.normalizeDigest("  " + digest.toUpperCase(java.util.Locale.ROOT) + "\n"));
        assertNull(OfflineBundleDiff.normalizeDigest("not-a-digest"));
        assertNull(OfflineBundleDiff.normalizeDigest(null));

        assertTrue(OfflineBundleDiff.digestsEqual(digest, digest));
        assertFalse(OfflineBundleDiff.digestsEqual(digest, hash("module-v2")));
        assertFalse(OfflineBundleDiff.digestsEqual(digest, "short"));
        assertTrue(OfflineBundleDiff.matchesDigest("module-v1".getBytes(StandardCharsets.UTF_8), digest));
        assertFalse(OfflineBundleDiff.matchesDigest(null, digest));
    }

    @Test
    public void manifestFormatIsSortedAndParsePoisonsConflictingDuplicates() {
        String hA = hash("alpha");
        String hB = hash("beta");
        String hB2 = hash("beta-v2");

        Map<String, String> map = new LinkedHashMap<String, String>();
        map.put("beta", hB);
        map.put("alpha", hA);
        String tsv = OfflineBundleDiff.formatManifest(map);
        assertEquals("alpha\t" + hA + "\nbeta\t" + hB + "\n", tsv);

        String mixed = "alpha\t" + hA + "\r\n"
                + "malformed-line\n"
                + "beta\t" + hB + "\n"
                + "beta\t" + hB2 + "\n"
                + "alpha\t" + hA + "\n";
        Map<String, String> parsed = OfflineBundleDiff.parseManifest(mixed);
        assertEquals(1, parsed.size());
        assertEquals(hA, parsed.get("alpha"));
        assertFalse(parsed.containsKey("beta"));

        try {
            OfflineBundleDiff.formatManifest(Collections.singletonMap("../evil", hA));
            fail("Expected IllegalArgumentException for invalid module ID");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("Invalid offline module ID"));
        }
    }

    @Test
    public void planPartitionsModulesDeterministicallyAndFormatsSummary() {
        String hKeep = hash("keep");
        String hOld = hash("stale-old");
        String hNew = hash("stale-new");
        String hMissing = hash("fresh");
        String hRemoved = hash("retired");

        Map<String, String> installed = new LinkedHashMap<String, String>();
        installed.put("keep", hKeep);
        installed.put("stale-app", hOld);
        installed.put("retired-app", hRemoved);
        installed.put("corrupt-app", "bad-digest");

        Map<String, String> remote = new LinkedHashMap<String, String>();
        remote.put("keep", hKeep);
        remote.put("stale-app", hNew);
        remote.put("fresh-app", hMissing);

        OfflineBundleDiff.RefreshPlan plan = OfflineBundleDiff.plan(installed, remote);
        assertTrue(plan.hasDownloads());
        assertTrue(plan.hasChanges());
        assertFalse(plan.isUpToDate());
        assertEquals(2, plan.downloadCount());
        assertEquals(3, plan.totalRemoteCount());
        assertEquals(1, plan.staleCount());
        assertEquals(1, plan.missingCount());
        assertEquals(1, plan.removedCount());
        assertEquals(1, plan.unchangedCount());
        assertEquals(Collections.singleton("fresh-app"), plan.missing());
        assertEquals(OfflineBundleDiff.ModuleState.UNCHANGED, plan.stateOf("keep"));
        assertEquals(OfflineBundleDiff.ModuleState.STALE, plan.stateOf("stale-app"));
        assertEquals(OfflineBundleDiff.ModuleState.MISSING, plan.stateOf("fresh-app"));
        assertEquals(OfflineBundleDiff.ModuleState.REMOVED, plan.stateOf("retired-app"));
        assertNull(plan.stateOf("unknown"));
        assertEquals("download 2 (1 new, 1 stale), remove 1, keep 1", plan.formatSummary());

        OfflineBundleDiff.RefreshPlan empty = OfflineBundleDiff.emptyPlan();
        assertTrue(empty.isUpToDate());
        assertEquals("up to date (0 modules)", empty.formatSummary());
    }

    @Test
    public void applyOutcomesAndMergeManifestFailClosedOnErrorsAndInvalidUpdates() {
        String hA = hash("a");
        String hB = hash("b");
        String hC = hash("c");

        Map<String, String> current = new LinkedHashMap<String, String>();
        current.put("alpha", hA);
        current.put("beta", hB);

        OfflineBundleDiff.RefreshOutcome okUpdate = new OfflineBundleDiff.RefreshOutcome(
                "gamma", OfflineBundleDiff.ModuleState.UNCHANGED, hC, hC, null);
        OfflineBundleDiff.RefreshOutcome failedUpdate = new OfflineBundleDiff.RefreshOutcome(
                "delta", OfflineBundleDiff.ModuleState.STALE, hA, hC, "network timeout");
        OfflineBundleDiff.RefreshOutcome removed = new OfflineBundleDiff.RefreshOutcome(
                "beta", OfflineBundleDiff.ModuleState.REMOVED, null, null, null);

        assertTrue(okUpdate.isUpToDate());
        assertTrue(failedUpdate.hasError());
        assertTrue(failedUpdate.hasRetainedModule());

        Map<String, String> next = OfflineBundleDiff.applyOutcomes(
                current, Arrays.asList(okUpdate, failedUpdate, removed), Collections.<String>emptySet());
        assertEquals(2, next.size());
        assertEquals(hA, next.get("alpha"));
        assertEquals(hC, next.get("gamma"));
        assertFalse(next.containsKey("beta"));
        assertFalse(next.containsKey("delta"));

        Set<String> removals = new LinkedHashSet<String>(Collections.singletonList("alpha"));
        Map<String, String> merged = OfflineBundleDiff.mergeManifest(
                next, Collections.singletonMap("beta", hB), removals);
        assertEquals(2, merged.size());
        assertEquals(hB, merged.get("beta"));
        assertEquals(hC, merged.get("gamma"));
        assertFalse(merged.containsKey("alpha"));
    }
}
