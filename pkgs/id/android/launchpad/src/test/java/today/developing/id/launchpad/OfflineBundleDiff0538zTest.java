package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Set;
import java.util.TreeSet;
import org.junit.Test;

/**
 * Pure-JVM JUnit 4 tests for {@link OfflineBundleDiff} digest validation,
 * manifest parsing/poisoning, differential refresh planning, and merging
 * (Refs #5199).
 */
public final class OfflineBundleDiff0538zTest {

    private static final String DIGEST_A =
            "000000000000000000000000000000000000000000000000000000000000000a";
    private static final String DIGEST_B =
            "000000000000000000000000000000000000000000000000000000000000000b";
    private static final String DIGEST_C =
            "000000000000000000000000000000000000000000000000000000000000000c";

    @Test
    public void sha256AndNormalizeDigestEnforceStrict64HexFormat() {
        byte[] sample = "offline-bundle-0538z".getBytes(StandardCharsets.UTF_8);
        String digest = OfflineBundleDiff.sha256Hex(sample);
        assertTrue(OfflineBundleDiff.isValidDigest(digest));
        assertTrue(OfflineBundleDiff.matchesDigest(sample, digest));
        assertFalse(OfflineBundleDiff.matchesDigest(sample, DIGEST_A));

        assertEquals(DIGEST_A, OfflineBundleDiff.normalizeDigest("  " + DIGEST_A.toUpperCase() + "  "));
        assertNull(OfflineBundleDiff.normalizeDigest(null));
        assertNull(OfflineBundleDiff.normalizeDigest("not-a-digest"));
        assertFalse(OfflineBundleDiff.isValidDigest(DIGEST_A.toUpperCase()));
    }

    @Test
    public void formatAndParseManifestSortDeterministicallyAndDropConflictingDuplicates() {
        Map<String, String> input = new LinkedHashMap<String, String>();
        input.put("zeta", DIGEST_B);
        input.put("alpha", DIGEST_A);

        String tsv = OfflineBundleDiff.formatManifest(input);
        assertEquals("alpha\t" + DIGEST_A + "\nzeta\t" + DIGEST_B + "\n", tsv);
        assertEquals(input, OfflineBundleDiff.parseManifest(tsv));

        // Conflicting duplicate IDs fail closed by poisoning that ID while keeping valid rows.
        String poisoned = "alpha\t" + DIGEST_A + "\r\n"
                + "alpha\t" + DIGEST_B + "\n"
                + "malformed-line\n"
                + "beta\t" + DIGEST_C + "\n";
        Map<String, String> parsed = OfflineBundleDiff.parseManifest(poisoned);
        assertEquals(Collections.singletonMap("beta", DIGEST_C), parsed);
    }

    @Test
    public void planPartitionsUnchangedStaleMissingAndRemovedModules() {
        Map<String, String> installed = new LinkedHashMap<String, String>();
        installed.put("keep", DIGEST_A);
        installed.put("stale", DIGEST_A);
        installed.put("old", DIGEST_C);
        installed.put("bad-digest-entry", "short");

        Map<String, String> remote = new LinkedHashMap<String, String>();
        remote.put("keep", DIGEST_A);
        remote.put("stale", DIGEST_B);
        remote.put("fresh", DIGEST_C);

        OfflineBundleDiff.RefreshPlan plan = OfflineBundleDiff.plan(installed, remote);
        assertTrue(plan.hasDownloads());
        assertTrue(plan.hasChanges());
        assertFalse(plan.isUpToDate());
        assertEquals(2, plan.downloadCount());
        assertEquals(1, plan.staleCount());
        assertEquals(1, plan.missingCount());
        assertEquals(1, plan.removedCount());
        assertEquals(1, plan.unchangedCount());
        assertEquals(3, plan.totalRemoteCount());
        assertEquals(Collections.singleton("fresh"), plan.missing());

        assertEquals(OfflineBundleDiff.ModuleState.UNCHANGED, plan.stateOf("keep"));
        assertEquals(OfflineBundleDiff.ModuleState.STALE, plan.stateOf("stale"));
        assertEquals(OfflineBundleDiff.ModuleState.MISSING, plan.stateOf("fresh"));
        assertEquals(OfflineBundleDiff.ModuleState.REMOVED, plan.stateOf("old"));
        assertNull(plan.stateOf("unknown"));
        assertEquals("download 2 (1 new, 1 stale), remove 1, keep 1", plan.formatSummary());
    }

    @Test
    public void emptyPlanAndUpToDateSummaryAreConsistent() {
        OfflineBundleDiff.RefreshPlan empty = OfflineBundleDiff.emptyPlan();
        assertTrue(empty.isUpToDate());
        assertFalse(empty.hasDownloads());
        assertFalse(empty.hasChanges());
        assertEquals("up to date (0 modules)", empty.formatSummary());

        Map<String, String> single = Collections.singletonMap("solo", DIGEST_A);
        OfflineBundleDiff.RefreshPlan one = OfflineBundleDiff.plan(single, single);
        assertTrue(one.isUpToDate());
        assertEquals("up to date (1 module)", one.formatSummary());
    }

    @Test
    public void applyOutcomesAndMergeManifestIgnoreErroredOutcomesAndApplyRemovals() {
        Map<String, String> base = new LinkedHashMap<String, String>();
        base.put("keep", DIGEST_A);
        base.put("drop", DIGEST_B);

        OfflineBundleDiff.RefreshOutcome okNew = new OfflineBundleDiff.RefreshOutcome(
                "added", OfflineBundleDiff.ModuleState.UNCHANGED, DIGEST_C, DIGEST_C, null);
        OfflineBundleDiff.RefreshOutcome errored = new OfflineBundleDiff.RefreshOutcome(
                "broken", OfflineBundleDiff.ModuleState.UNCHANGED, DIGEST_C, DIGEST_C, "io error");
        OfflineBundleDiff.RefreshOutcome removed = new OfflineBundleDiff.RefreshOutcome(
                "drop", OfflineBundleDiff.ModuleState.REMOVED, null, null, null);

        assertTrue(okNew.isUpToDate());
        assertTrue(okNew.hasRetainedModule());
        assertFalse(errored.isUpToDate());
        assertTrue(errored.hasError());

        Map<String, String> afterOutcomes = OfflineBundleDiff.applyOutcomes(
                base, Arrays.asList(okNew, errored, removed), Collections.<String>emptySet());
        assertEquals(2, afterOutcomes.size());
        assertEquals(DIGEST_A, afterOutcomes.get("keep"));
        assertEquals(DIGEST_C, afterOutcomes.get("added"));
        assertFalse(afterOutcomes.containsKey("drop"));
        assertFalse(afterOutcomes.containsKey("broken"));

        Set<String> removals = new TreeSet<String>(Collections.singleton("keep"));
        Map<String, String> merged = OfflineBundleDiff.mergeManifest(
                afterOutcomes, Collections.singletonMap("updated", DIGEST_B), removals);
        assertEquals(2, merged.size());
        assertEquals(DIGEST_C, merged.get("added"));
        assertEquals(DIGEST_B, merged.get("updated"));
        assertFalse(merged.containsKey("keep"));
    }
}
