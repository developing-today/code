package today.developing.id.launchpad;

import org.junit.Test;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Set;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

/**
 * Pure-JDK unit tests for {@link OfflineBundleDiff} SHA-256 digest manifests,
 * differential refresh planning, outcome application, and fail-closed merging.
 * Refs #788.
 */
public final class OfflineBundleDiff20261230_0240zTest {

    private static final String DIGEST_A =
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    private static final String DIGEST_B =
            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    private static final String DIGEST_C =
            "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
    private static final String DIGEST_D =
            "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";

    @Test
    public void digestValidationNormalizationAndHashingContracts() {
        byte[] payload = "offline-wasm-module".getBytes(StandardCharsets.UTF_8);
        String computed = OfflineBundleDiff.sha256Hex(payload);
        assertTrue(OfflineBundleDiff.isValidDigest(computed));
        assertTrue(OfflineBundleDiff.matchesDigest(payload, computed));
        assertFalse(OfflineBundleDiff.matchesDigest(payload, DIGEST_A));
        assertFalse(OfflineBundleDiff.matchesDigest(null, computed));

        assertEquals(DIGEST_A, OfflineBundleDiff.normalizeDigest("  " + DIGEST_A.toUpperCase() + "\n"));
        assertNull(OfflineBundleDiff.normalizeDigest(null));
        assertNull(OfflineBundleDiff.normalizeDigest("not-a-digest"));
        assertFalse(OfflineBundleDiff.isValidDigest(DIGEST_A.toUpperCase()));
        assertTrue(OfflineBundleDiff.digestsEqual(DIGEST_A, DIGEST_A));
        assertFalse(OfflineBundleDiff.digestsEqual(DIGEST_A, DIGEST_B));
        assertFalse(OfflineBundleDiff.digestsEqual(DIGEST_A, "short"));
    }

    @Test
    public void formatAndParseManifestRoundTripAndPoisonConflictingDuplicates() {
        Map<String, String> input = new LinkedHashMap<String, String>();
        input.put("zeta-app", DIGEST_B);
        input.put("alpha-app", DIGEST_A);
        String tsv = OfflineBundleDiff.formatManifest(input);
        assertEquals("alpha-app\t" + DIGEST_A + "\nzeta-app\t" + DIGEST_B + "\n", tsv);
        assertEquals(input, OfflineBundleDiff.parseManifest(tsv));
        assertEquals("", OfflineBundleDiff.formatManifest(Collections.<String, String>emptyMap()));

        // Conflicting duplicate ID must be poisoned (dropped) so it is re-fetched;
        // identical duplicate ID remains intact; malformed lines are ignored.
        String raw = ""
                + "alpha-app\t" + DIGEST_A + "\r\n"
                + "alpha-app\t" + DIGEST_A + "\n"
                + "conflict-app\t" + DIGEST_A + "\n"
                + "conflict-app\t" + DIGEST_B + "\n"
                + "bad line without tab\n"
                + "BAD_ID\t" + DIGEST_C + "\n"
                + "gamma-app\tnothex\n"
                + "beta-app\t" + DIGEST_C + "\n";
        Map<String, String> parsed = OfflineBundleDiff.parseManifest(raw);
        assertEquals(2, parsed.size());
        assertEquals(DIGEST_A, parsed.get("alpha-app"));
        assertEquals(DIGEST_C, parsed.get("beta-app"));
        assertFalse(parsed.containsKey("conflict-app"));
    }

    @Test
    public void planPartitionsUnchangedStaleMissingAndRemovedModules() {
        Map<String, String> installed = new HashMap<String, String>();
        installed.put("same-app", DIGEST_A);
        installed.put("stale-app", DIGEST_B);
        installed.put("old-app", DIGEST_C);
        installed.put("corrupt-app", "not-a-valid-sha256");

        Map<String, String> remote = new HashMap<String, String>();
        remote.put("same-app", DIGEST_A);
        remote.put("stale-app", DIGEST_D);
        remote.put("new-app", DIGEST_C);
        remote.put("corrupt-app", DIGEST_B);

        OfflineBundleDiff.RefreshPlan plan = OfflineBundleDiff.plan(installed, remote);
        assertTrue(plan.hasDownloads());
        assertTrue(plan.hasChanges());
        assertFalse(plan.isUpToDate());
        assertEquals(3, plan.downloadCount());
        assertEquals(4, plan.totalRemoteCount());
        assertEquals(1, plan.staleCount());
        assertEquals(2, plan.missingCount());
        assertEquals(1, plan.removedCount());
        assertEquals(1, plan.unchangedCount());

        assertEquals(OfflineBundleDiff.ModuleState.UNCHANGED, plan.stateOf("same-app"));
        assertEquals(OfflineBundleDiff.ModuleState.STALE, plan.stateOf("stale-app"));
        assertEquals(OfflineBundleDiff.ModuleState.MISSING, plan.stateOf("new-app"));
        assertEquals(OfflineBundleDiff.ModuleState.MISSING, plan.stateOf("corrupt-app"));
        assertEquals(OfflineBundleDiff.ModuleState.REMOVED, plan.stateOf("old-app"));
        assertNull(plan.stateOf("unknown-app"));
        assertNull(plan.stateOf(null));

        Set<String> expectedMissing = new HashSet<String>(Arrays.asList("corrupt-app", "new-app"));
        assertEquals(expectedMissing, plan.missing());
        assertEquals("download 3 (2 new, 1 stale), remove 1, keep 1", plan.formatSummary());

        OfflineBundleDiff.RefreshPlan empty = OfflineBundleDiff.emptyPlan();
        assertTrue(empty.isUpToDate());
        assertFalse(empty.hasChanges());
        assertEquals("up to date (0 modules)", empty.formatSummary());
    }

    @Test
    public void planAndFormatFailClosedOnInvalidRemoteInputs() {
        Map<String, String> badId = Collections.singletonMap("INVALID_ID", DIGEST_A);
        try {
            OfflineBundleDiff.plan(Collections.<String, String>emptyMap(), badId);
            fail("Expected IllegalArgumentException for invalid remote ID");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("INVALID_ID"));
        }

        Map<String, String> badDigest = Collections.singletonMap("valid-app", "deadbeef");
        try {
            OfflineBundleDiff.formatManifest(badDigest);
            fail("Expected IllegalArgumentException for invalid digest");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("valid-app"));
        }
    }

    @Test
    public void applyOutcomesAndMergeManifestRespectErrorsAndRemovals() {
        Map<String, String> current = new HashMap<String, String>();
        current.put("keep-app", DIGEST_A);
        current.put("drop-app", DIGEST_B);
        current.put("outcome-removed", DIGEST_C);
        current.put("bad-entry", "invalid");

        OfflineBundleDiff.RefreshOutcome okUpdate = new OfflineBundleDiff.RefreshOutcome(
                "fresh-app", OfflineBundleDiff.ModuleState.UNCHANGED, DIGEST_D, DIGEST_D, null);
        OfflineBundleDiff.RefreshOutcome errored = new OfflineBundleDiff.RefreshOutcome(
                "fail-app", OfflineBundleDiff.ModuleState.UNCHANGED, DIGEST_A, DIGEST_B, "network timeout");
        OfflineBundleDiff.RefreshOutcome removedOutcome = new OfflineBundleDiff.RefreshOutcome(
                "outcome-removed", OfflineBundleDiff.ModuleState.REMOVED, null, null, null);

        assertTrue(okUpdate.isUpToDate());
        assertTrue(okUpdate.hasRetainedModule());
        assertTrue(errored.hasError());
        assertFalse(errored.isUpToDate());

        Map<String, String> next = OfflineBundleDiff.applyOutcomes(
                current,
                Arrays.asList(okUpdate, errored, removedOutcome),
                Collections.singleton("drop-app"));
        assertEquals(2, next.size());
        assertEquals(DIGEST_A, next.get("keep-app"));
        assertEquals(DIGEST_D, next.get("fresh-app"));

        Map<String, String> merged = OfflineBundleDiff.mergeManifest(
                next,
                Collections.singletonMap("keep-app", DIGEST_C),
                Collections.singleton("fresh-app"));
        assertEquals(Collections.singletonMap("keep-app", DIGEST_C), merged);
    }
}
