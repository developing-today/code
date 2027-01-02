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
 * Pure-JVM unit tests for {@link OfflineBundleDiff} fail-closed manifest parsing,
 * differential refresh planning, outcome application, and incremental manifest merges.
 *
 * Refs #29615, #20785.
 */
public final class OfflineBundleDiff2327zTest {
    private static final String DIGEST_A =
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    private static final String DIGEST_B =
            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    private static final String DIGEST_C =
            "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
    private static final String DIGEST_D =
            "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";

    @Test
    public void manifestFormatAndParseFailClosedOnConflictingDuplicates() {
        Map<String, String> input = new LinkedHashMap<String, String>();
        input.put("zeta-app", DIGEST_B);
        input.put("alpha-app", DIGEST_A);

        String formatted = OfflineBundleDiff.formatManifest(input);
        assertEquals("alpha-app\t" + DIGEST_A + "\nzeta-app\t" + DIGEST_B + "\n", formatted);
        assertEquals(input, OfflineBundleDiff.parseManifest(formatted));

        // CRLF, malformed lines, identical duplicates (kept), and conflicting duplicates (poisoned/dropped).
        String noisy = "alpha-app\t" + DIGEST_A + "\r\n"
                + "alpha-app\t" + DIGEST_A + "\n"
                + "conflict-app\t" + DIGEST_A + "\n"
                + "conflict-app\t" + DIGEST_B + "\n"
                + "conflict-app\t" + DIGEST_A + "\n"
                + "bad line without tab\n"
                + "extra\ttab\t" + DIGEST_C + "\n"
                + "../escape\t" + DIGEST_C + "\n"
                + "short-digest\tabc123\n"
                + "beta-app\t" + DIGEST_C + "\n";

        Map<String, String> parsed = OfflineBundleDiff.parseManifest(noisy);
        assertEquals(2, parsed.size());
        assertEquals(DIGEST_A, parsed.get("alpha-app"));
        assertEquals(DIGEST_C, parsed.get("beta-app"));
        assertFalse(parsed.containsKey("conflict-app"));

        // Invalid ID or digest fails closed on formatManifest.
        Map<String, String> badId = Collections.singletonMap("../evil", DIGEST_A);
        try {
            OfflineBundleDiff.formatManifest(badId);
            fail("Expected IllegalArgumentException for invalid module ID");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("Invalid offline module ID"));
        }

        Map<String, String> badDigest = Collections.singletonMap("alpha-app", "NOT_HEX");
        try {
            OfflineBundleDiff.formatManifest(badDigest);
            fail("Expected IllegalArgumentException for invalid digest");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("Invalid SHA-256 digest"));
        }
    }

    @Test
    public void differentialPlanPartitionsMissingStaleUnchangedAndRemoved() {
        Map<String, String> installed = new HashMap<String, String>();
        installed.put("keep-app", DIGEST_A);
        installed.put("stale-app", DIGEST_A);
        installed.put("removed-app", DIGEST_B);
        installed.put("corrupt-local", "not-a-sha256");
        installed.put("../ignored", DIGEST_C);

        Map<String, String> remote = new HashMap<String, String>();
        remote.put("keep-app", DIGEST_A);
        remote.put("stale-app", DIGEST_B);
        remote.put("new-app", DIGEST_C);
        remote.put("corrupt-local", DIGEST_D);

        OfflineBundleDiff.RefreshPlan plan = OfflineBundleDiff.plan(installed, remote);
        assertTrue(plan.hasDownloads());
        assertTrue(plan.hasChanges());
        assertFalse(plan.isUpToDate());
        assertEquals(4, plan.totalRemoteCount());
        assertEquals(3, plan.downloadCount());
        assertEquals(1, plan.staleCount());
        assertEquals(2, plan.missingCount());
        assertEquals(1, plan.unchangedCount());
        assertEquals(1, plan.removedCount());

        assertEquals(OfflineBundleDiff.ModuleState.UNCHANGED, plan.stateOf("keep-app"));
        assertEquals(OfflineBundleDiff.ModuleState.STALE, plan.stateOf("stale-app"));
        assertEquals(OfflineBundleDiff.ModuleState.MISSING, plan.stateOf("new-app"));
        assertEquals(OfflineBundleDiff.ModuleState.MISSING, plan.stateOf("corrupt-local"));
        assertEquals(OfflineBundleDiff.ModuleState.REMOVED, plan.stateOf("removed-app"));
        assertNull(plan.stateOf("unknown-app"));
        assertNull(plan.stateOf(null));

        Set<String> expectedMissing = new HashSet<String>(Arrays.asList("corrupt-local", "new-app"));
        assertEquals(expectedMissing, plan.missing());
        assertEquals("download 3 (2 new, 1 stale), remove 1, keep 1", plan.formatSummary());

        OfflineBundleDiff.RefreshPlan empty = OfflineBundleDiff.emptyPlan();
        assertTrue(empty.isUpToDate());
        assertFalse(empty.hasDownloads());
        assertFalse(empty.hasChanges());
        assertEquals("up to date (0 modules)", empty.formatSummary());

        OfflineBundleDiff.RefreshPlan single = OfflineBundleDiff.plan(
                Collections.singletonMap("solo-app", DIGEST_A),
                Collections.singletonMap("solo-app", DIGEST_A));
        assertTrue(single.isUpToDate());
        assertEquals("up to date (1 module)", single.formatSummary());

        try {
            OfflineBundleDiff.plan(installed, Collections.singletonMap("bad-remote", "short"));
            fail("Expected IllegalArgumentException for invalid remote digest");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("Invalid remote SHA-256 digest"));
        }
    }

    @Test
    public void applyOutcomesMergeManifestAndDigestHelpersEnforceInvariants() {
        byte[] payload = "roc-wasm-module".getBytes(StandardCharsets.UTF_8);
        String computed = OfflineBundleDiff.sha256Hex(payload);
        assertTrue(OfflineBundleDiff.isValidDigest(computed));
        assertTrue(OfflineBundleDiff.matchesDigest(payload, computed));
        assertFalse(OfflineBundleDiff.matchesDigest(payload, DIGEST_A));
        assertFalse(OfflineBundleDiff.matchesDigest(null, computed));
        assertEquals(computed, OfflineBundleDiff.normalizeDigest("  " + computed.toUpperCase() + " \n"));
        assertNull(OfflineBundleDiff.normalizeDigest("too-short"));
        assertTrue(OfflineBundleDiff.digestsEqual(computed, computed));
        assertFalse(OfflineBundleDiff.digestsEqual(computed, "invalid"));

        Map<String, String> current = new HashMap<String, String>();
        current.put("keep-app", DIGEST_A);
        current.put("drop-app", DIGEST_B);
        current.put("corrupt-entry", "bad");

        OfflineBundleDiff.RefreshOutcome okUpdate = new OfflineBundleDiff.RefreshOutcome(
                "new-app", OfflineBundleDiff.ModuleState.UNCHANGED, DIGEST_C, DIGEST_C, null);
        OfflineBundleDiff.RefreshOutcome failedUpdate = new OfflineBundleDiff.RefreshOutcome(
                "failed-app", OfflineBundleDiff.ModuleState.STALE, DIGEST_A, DIGEST_D, "network timeout");
        OfflineBundleDiff.RefreshOutcome removedOutcome = new OfflineBundleDiff.RefreshOutcome(
                "keep-app", OfflineBundleDiff.ModuleState.REMOVED, null, null, null);

        assertTrue(okUpdate.isUpToDate());
        assertTrue(okUpdate.hasRetainedModule());
        assertTrue(failedUpdate.hasError());
        assertFalse(failedUpdate.isUpToDate());
        assertTrue(failedUpdate.hasRetainedModule());
        assertFalse(removedOutcome.hasRetainedModule());

        Map<String, String> afterOutcomes = OfflineBundleDiff.applyOutcomes(
                current,
                Arrays.asList(okUpdate, failedUpdate, removedOutcome),
                Collections.singleton("drop-app"));
        assertEquals(1, afterOutcomes.size());
        assertEquals(DIGEST_C, afterOutcomes.get("new-app"));

        Map<String, String> merged = OfflineBundleDiff.mergeManifest(
                current,
                Collections.singletonMap("fresh-app", DIGEST_D),
                Collections.singleton("drop-app"));
        assertEquals(2, merged.size());
        assertEquals(DIGEST_A, merged.get("keep-app"));
        assertEquals(DIGEST_D, merged.get("fresh-app"));
        assertFalse(merged.containsKey("corrupt-entry"));

        try {
            OfflineBundleDiff.mergeManifest(
                    current,
                    Collections.singletonMap("fresh-app", "bad-hex"),
                    Collections.<String>emptySet());
            fail("Expected IllegalArgumentException for invalid update digest");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("Invalid SHA-256 digest in manifest update"));
        }
    }
}
