package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import org.junit.Test;

public final class OfflineBundleDiff0547zTest {

    private static final String DIGEST_A = OfflineBundleDiff.sha256Hex("module-a".getBytes(StandardCharsets.UTF_8));
    private static final String DIGEST_B = OfflineBundleDiff.sha256Hex("module-b".getBytes(StandardCharsets.UTF_8));
    private static final String DIGEST_C = OfflineBundleDiff.sha256Hex("module-c".getBytes(StandardCharsets.UTF_8));

    @Test
    public void digestValidationNormalizationAndManifestPoisoningFailClosed() {
        assertTrue(OfflineBundleDiff.isValidDigest(DIGEST_A));
        assertFalse(OfflineBundleDiff.isValidDigest("not-a-digest"));
        assertEquals(DIGEST_A, OfflineBundleDiff.normalizeDigest("  " + DIGEST_A.toUpperCase() + " \n"));
        assertNull(OfflineBundleDiff.normalizeDigest("xyz"));
        assertTrue(OfflineBundleDiff.matchesDigest("module-a".getBytes(StandardCharsets.UTF_8), DIGEST_A));
        assertFalse(OfflineBundleDiff.matchesDigest("module-b".getBytes(StandardCharsets.UTF_8), DIGEST_A));

        String raw = "alpha\t" + DIGEST_A + "\n"
                + "conflict\t" + DIGEST_A + "\n"
                + "conflict\t" + DIGEST_B + "\n"
                + "malformed_line_without_tab\n"
                + "beta\t" + DIGEST_B + "\r\n";
        Map<String, String> parsed = OfflineBundleDiff.parseManifest(raw);
        assertEquals(2, parsed.size());
        assertEquals(DIGEST_A, parsed.get("alpha"));
        assertEquals(DIGEST_B, parsed.get("beta"));
        assertFalse(parsed.containsKey("conflict"));
    }

    @Test
    public void refreshPlanPartitionsUnchangedStaleMissingAndRemovedDeterministically() {
        Map<String, String> installed = new HashMap<String, String>();
        installed.put("keep", DIGEST_A);
        installed.put("stale", DIGEST_A);
        installed.put("old", DIGEST_C);
        installed.put("bad-entry", "short");

        Map<String, String> remote = new HashMap<String, String>();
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
        assertEquals(Collections.singleton("fresh"), plan.missing());
        assertEquals(OfflineBundleDiff.ModuleState.UNCHANGED, plan.stateOf("keep"));
        assertEquals(OfflineBundleDiff.ModuleState.STALE, plan.stateOf("stale"));
        assertEquals(OfflineBundleDiff.ModuleState.MISSING, plan.stateOf("fresh"));
        assertEquals(OfflineBundleDiff.ModuleState.REMOVED, plan.stateOf("old"));
        assertNull(plan.stateOf("unknown"));
        assertEquals("download 2 (1 new, 1 stale), remove 1, keep 1", plan.formatSummary());
    }

    @Test
    public void applyOutcomesAndMergeManifestIgnoreErroredOutcomesAndApplyRemovals() {
        Map<String, String> base = new HashMap<String, String>();
        base.put("keep", DIGEST_A);
        base.put("drop", DIGEST_B);

        OfflineBundleDiff.RefreshOutcome okUpdate = new OfflineBundleDiff.RefreshOutcome(
                "added", OfflineBundleDiff.ModuleState.UNCHANGED, DIGEST_C, DIGEST_C, null);
        OfflineBundleDiff.RefreshOutcome errored = new OfflineBundleDiff.RefreshOutcome(
                "failed", OfflineBundleDiff.ModuleState.UNCHANGED, DIGEST_C, DIGEST_C, "checksum mismatch");
        assertTrue(okUpdate.isUpToDate());
        assertTrue(okUpdate.hasRetainedModule());
        assertTrue(errored.hasError());
        assertFalse(errored.isUpToDate());

        Map<String, String> next = OfflineBundleDiff.applyOutcomes(
                base,
                Arrays.asList(okUpdate, errored),
                new HashSet<String>(Collections.singletonList("drop")));
        assertEquals(2, next.size());
        assertEquals(DIGEST_A, next.get("keep"));
        assertEquals(DIGEST_C, next.get("added"));
        assertFalse(next.containsKey("drop"));
        assertFalse(next.containsKey("failed"));

        Map<String, String> merged = OfflineBundleDiff.mergeManifest(
                base,
                Collections.singletonMap("keep", DIGEST_C),
                Collections.singleton("drop"));
        assertEquals(Collections.singletonMap("keep", DIGEST_C), merged);
        assertTrue(OfflineBundleDiff.emptyPlan().isUpToDate());
    }
}
