package today.developing.id.launchpad;

import org.junit.Test;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

public final class OfflineBundleDiff1432zTest {
    private static final String DIGEST_A =
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    private static final String DIGEST_B =
            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    private static final String DIGEST_C =
            "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
    private static final String DIGEST_D =
            "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";

    @Test
    public void digestValidationNormalizationAndSha256Matching() {
        byte[] payload = "roc-wasm-module-bytes".getBytes(StandardCharsets.UTF_8);
        String computed = OfflineBundleDiff.sha256Hex(payload);

        assertTrue(OfflineBundleDiff.isValidDigest(computed));
        assertTrue(OfflineBundleDiff.matchesDigest(payload, computed));
        assertFalse(OfflineBundleDiff.matchesDigest(payload, DIGEST_A));
        assertTrue(OfflineBundleDiff.digestsEqual(computed, computed));
        assertFalse(OfflineBundleDiff.digestsEqual(computed, "not-a-digest"));

        assertEquals(DIGEST_A, OfflineBundleDiff.normalizeDigest("  " + DIGEST_A.toUpperCase() + "\n"));
        assertNull(OfflineBundleDiff.normalizeDigest("xyz"));
        assertNull(OfflineBundleDiff.normalizeDigest(null));
    }

    @Test
    public void manifestFormatParseAndConflictPoisoningFailClosed() {
        Map<String, String> input = new HashMap<String, String>();
        input.put("zeta-app", DIGEST_B);
        input.put("alpha-app", DIGEST_A);

        String formatted = OfflineBundleDiff.formatManifest(input);
        assertEquals("alpha-app\t" + DIGEST_A + "\nzeta-app\t" + DIGEST_B + "\n", formatted);
        assertEquals(input, OfflineBundleDiff.parseManifest(formatted));

        // Duplicate conflicting digests for the same ID poison that ID (fail closed).
        String conflicting = "alpha-app\t" + DIGEST_A + "\r\n"
                + "alpha-app\t" + DIGEST_B + "\n"
                + "bad line without tab\n"
                + "zeta-app\t" + DIGEST_C + "\n";
        Map<String, String> parsed = OfflineBundleDiff.parseManifest(conflicting);
        assertFalse(parsed.containsKey("alpha-app"));
        assertEquals(DIGEST_C, parsed.get("zeta-app"));
    }

    @Test
    public void refreshPlanPartitionsUnchangedStaleMissingAndRemoved() {
        Map<String, String> installed = new HashMap<String, String>();
        installed.put("keep-me", DIGEST_A);
        installed.put("update-me", DIGEST_B);
        installed.put("drop-me", DIGEST_C);
        installed.put("corrupt-local", "short");

        Map<String, String> remote = new HashMap<String, String>();
        remote.put("keep-me", DIGEST_A);
        remote.put("update-me", DIGEST_D);
        remote.put("brand-new", DIGEST_C);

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
        assertEquals(Collections.singleton("brand-new"), plan.missing());
        assertEquals(OfflineBundleDiff.ModuleState.UNCHANGED, plan.stateOf("keep-me"));
        assertEquals(OfflineBundleDiff.ModuleState.STALE, plan.stateOf("update-me"));
        assertEquals(OfflineBundleDiff.ModuleState.MISSING, plan.stateOf("brand-new"));
        assertEquals(OfflineBundleDiff.ModuleState.REMOVED, plan.stateOf("drop-me"));
        assertNull(plan.stateOf("corrupt-local"));
        assertEquals("download 2 (1 new, 1 stale), remove 1, keep 1", plan.formatSummary());
        assertTrue(OfflineBundleDiff.emptyPlan().isUpToDate());
        assertEquals("up to date (0 modules)", OfflineBundleDiff.emptyPlan().formatSummary());
    }

    @Test
    public void applyOutcomesAndMergeManifestEnforceFailClosedSemantics() {
        Map<String, String> current = new HashMap<String, String>();
        current.put("app-a", DIGEST_A);
        current.put("app-b", DIGEST_B);

        OfflineBundleDiff.RefreshOutcome okUpdate = new OfflineBundleDiff.RefreshOutcome(
                "app-c", OfflineBundleDiff.ModuleState.UNCHANGED, DIGEST_C, DIGEST_C, null);
        OfflineBundleDiff.RefreshOutcome failedUpdate = new OfflineBundleDiff.RefreshOutcome(
                "app-d", OfflineBundleDiff.ModuleState.UNCHANGED, DIGEST_D, DIGEST_D, "network timeout");
        OfflineBundleDiff.RefreshOutcome removedOutcome = new OfflineBundleDiff.RefreshOutcome(
                "app-b", OfflineBundleDiff.ModuleState.REMOVED, null, null, null);

        assertTrue(okUpdate.isUpToDate());
        assertTrue(okUpdate.hasRetainedModule());
        assertTrue(failedUpdate.hasError());
        assertFalse(failedUpdate.isUpToDate());

        Map<String, String> next = OfflineBundleDiff.applyOutcomes(
                current,
                Arrays.asList(okUpdate, failedUpdate, removedOutcome),
                Collections.<String>emptySet());
        assertEquals(DIGEST_A, next.get("app-a"));
        assertEquals(DIGEST_C, next.get("app-c"));
        assertFalse(next.containsKey("app-b"));
        assertFalse(next.containsKey("app-d"));

        Set<String> removals = new HashSet<String>(Collections.singletonList("app-a"));
        Map<String, String> merged = OfflineBundleDiff.mergeManifest(
                next,
                Collections.singletonMap("app-e", DIGEST_D),
                removals);
        assertFalse(merged.containsKey("app-a"));
        assertEquals(DIGEST_C, merged.get("app-c"));
        assertEquals(DIGEST_D, merged.get("app-e"));

        try {
            OfflineBundleDiff.mergeManifest(
                    next,
                    Collections.singletonMap("INVALID_UPPERCASE", DIGEST_A),
                    Collections.<String>emptySet());
            fail("Expected IllegalArgumentException for invalid offline module ID");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("INVALID_UPPERCASE"));
        }
    }
}
