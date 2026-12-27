package today.developing.id.launchpad;

import org.junit.Test;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

public final class OfflineBundleDiff1143zTest {

    private static final String DIGEST_A = OfflineBundleDiff.sha256Hex("alpha".getBytes(StandardCharsets.UTF_8));
    private static final String DIGEST_B = OfflineBundleDiff.sha256Hex("beta".getBytes(StandardCharsets.UTF_8));
    private static final String DIGEST_C = OfflineBundleDiff.sha256Hex("gamma".getBytes(StandardCharsets.UTF_8));

    @Test
    public void digestHelpersValidateNormalizeAndCompareConstantTime() {
        assertTrue(OfflineBundleDiff.isValidDigest(DIGEST_A));
        assertFalse(OfflineBundleDiff.isValidDigest(DIGEST_A.toUpperCase()));
        assertFalse(OfflineBundleDiff.isValidDigest("short"));
        assertFalse(OfflineBundleDiff.isValidDigest(null));

        assertEquals(DIGEST_A, OfflineBundleDiff.normalizeDigest("  " + DIGEST_A.toUpperCase() + "\n"));
        assertNull(OfflineBundleDiff.normalizeDigest("not-hex"));
        assertNull(OfflineBundleDiff.normalizeDigest(null));

        assertTrue(OfflineBundleDiff.digestsEqual(DIGEST_A, DIGEST_A));
        assertFalse(OfflineBundleDiff.digestsEqual(DIGEST_A, DIGEST_B));
        assertFalse(OfflineBundleDiff.digestsEqual(DIGEST_A, "invalid"));

        assertTrue(OfflineBundleDiff.matchesDigest("alpha".getBytes(StandardCharsets.UTF_8), DIGEST_A));
        assertFalse(OfflineBundleDiff.matchesDigest("beta".getBytes(StandardCharsets.UTF_8), DIGEST_A));
        assertFalse(OfflineBundleDiff.matchesDigest(null, DIGEST_A));
    }

    @Test
    public void formatAndParseManifestRoundTripAndPoisonConflictingDuplicates() {
        Map<String, String> input = new HashMap<>();
        input.put("pong", DIGEST_B);
        input.put("alpha", DIGEST_A);
        String formatted = OfflineBundleDiff.formatManifest(input);
        assertEquals("alpha\t" + DIGEST_A + "\npong\t" + DIGEST_B + "\n", formatted);
        assertEquals(input, OfflineBundleDiff.parseManifest(formatted));

        // CRLF, malformed lines, and conflicting duplicate IDs (poisoned fail-closed).
        String messy = "alpha\t" + DIGEST_A + "\r\n"
                + "malformed-line\r\n"
                + "pong\t" + DIGEST_B + "\r\n"
                + "pong\t" + DIGEST_C + "\r\n"
                + "alpha\t" + DIGEST_A + "\r\n";
        Map<String, String> parsed = OfflineBundleDiff.parseManifest(messy);
        assertEquals(1, parsed.size());
        assertEquals(DIGEST_A, parsed.get("alpha"));
        assertNull(parsed.get("pong"));
    }

    @Test
    public void planPartitionsUnchangedStaleMissingAndRemovedModules() {
        OfflineBundleDiff.RefreshPlan empty = OfflineBundleDiff.emptyPlan();
        assertTrue(empty.isUpToDate());
        assertFalse(empty.hasChanges());
        assertEquals("up to date (0 modules)", empty.formatSummary());

        Map<String, String> installed = new HashMap<>();
        installed.put("keep", DIGEST_A);
        installed.put("stale", DIGEST_A);
        installed.put("old", DIGEST_B);
        installed.put("corrupt", "bad-digest");

        Map<String, String> remote = new HashMap<>();
        remote.put("keep", DIGEST_A);
        remote.put("stale", DIGEST_B);
        remote.put("fresh", DIGEST_C);
        remote.put("corrupt", DIGEST_C);

        OfflineBundleDiff.RefreshPlan plan = OfflineBundleDiff.plan(installed, remote);
        assertFalse(plan.isUpToDate());
        assertTrue(plan.hasDownloads());
        assertTrue(plan.hasChanges());
        assertEquals(1, plan.unchangedCount());
        assertEquals(1, plan.staleCount());
        assertEquals(2, plan.missingCount());
        assertEquals(1, plan.removedCount());
        assertEquals(4, plan.totalRemoteCount());
        assertEquals(OfflineBundleDiff.ModuleState.UNCHANGED, plan.stateOf("keep"));
        assertEquals(OfflineBundleDiff.ModuleState.STALE, plan.stateOf("stale"));
        assertEquals(OfflineBundleDiff.ModuleState.MISSING, plan.stateOf("fresh"));
        assertEquals(OfflineBundleDiff.ModuleState.REMOVED, plan.stateOf("old"));
        assertNull(plan.stateOf("unknown"));
        assertEquals(new HashSet<>(Arrays.asList("corrupt", "fresh")), plan.missing());
        assertEquals("download 3 (2 new, 1 stale), remove 1, keep 1", plan.formatSummary());
    }

    @Test
    public void applyOutcomesAndMergeManifestFailClosedOnErrors() {
        Map<String, String> current = new HashMap<>();
        current.put("keep", DIGEST_A);
        current.put("drop", DIGEST_B);

        OfflineBundleDiff.RefreshOutcome updated = new OfflineBundleDiff.RefreshOutcome(
                "added", OfflineBundleDiff.ModuleState.UNCHANGED, DIGEST_C, DIGEST_C, null);
        OfflineBundleDiff.RefreshOutcome errored = new OfflineBundleDiff.RefreshOutcome(
                "broken", OfflineBundleDiff.ModuleState.UNCHANGED, DIGEST_C, DIGEST_C, "network timeout");
        OfflineBundleDiff.RefreshOutcome removed = new OfflineBundleDiff.RefreshOutcome(
                "keep", OfflineBundleDiff.ModuleState.REMOVED, null, null, null);

        assertTrue(updated.isUpToDate());
        assertTrue(updated.hasRetainedModule());
        assertTrue(errored.hasError());
        assertFalse(errored.isUpToDate());

        Map<String, String> next = OfflineBundleDiff.applyOutcomes(
                current,
                Arrays.asList(updated, errored, removed),
                Collections.singleton("drop"));
        assertEquals(Collections.singletonMap("added", DIGEST_C), next);

        Map<String, String> merged = OfflineBundleDiff.mergeManifest(
                Collections.singletonMap("keep", DIGEST_A),
                Collections.singletonMap("added", DIGEST_B),
                Collections.singleton("keep"));
        assertEquals(Collections.singletonMap("added", DIGEST_B), merged);
    }
}
