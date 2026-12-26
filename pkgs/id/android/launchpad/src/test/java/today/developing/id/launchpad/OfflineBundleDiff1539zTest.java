package today.developing.id.launchpad;

import org.junit.Test;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.Map;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

/**
 * Pure-JVM JUnit 4 unit tests for {@link OfflineBundleDiff} SHA-256 digest manifests,
 * differential refresh planning, outcome application, and manifest merging (Refs #5199).
 */
public final class OfflineBundleDiff1539zTest {

    private static final String DIGEST_A =
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    private static final String DIGEST_B =
            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    private static final String DIGEST_C =
            "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

    @Test
    public void digestValidationNormalizationAndHashingWorkDeterministically() {
        assertEquals("digests.tsv", OfflineBundleDiff.MANIFEST_FILE);
        assertTrue(OfflineBundleDiff.isValidDigest(DIGEST_A));
        assertFalse(OfflineBundleDiff.isValidDigest(DIGEST_A.toUpperCase()));
        assertFalse(OfflineBundleDiff.isValidDigest("short"));
        assertFalse(OfflineBundleDiff.isValidDigest(null));

        assertEquals(DIGEST_A, OfflineBundleDiff.normalizeDigest("  " + DIGEST_A.toUpperCase() + "\n"));
        assertNull(OfflineBundleDiff.normalizeDigest("not-a-digest"));
        assertNull(OfflineBundleDiff.normalizeDigest(null));

        byte[] empty = new byte[0];
        String emptySha = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        assertEquals(emptySha, OfflineBundleDiff.sha256Hex(empty));
        assertTrue(OfflineBundleDiff.matchesDigest(empty, emptySha));
        assertFalse(OfflineBundleDiff.matchesDigest("hi".getBytes(StandardCharsets.UTF_8), emptySha));
        assertFalse(OfflineBundleDiff.matchesDigest(null, emptySha));
        assertTrue(OfflineBundleDiff.digestsEqual(DIGEST_A, DIGEST_A));
        assertFalse(OfflineBundleDiff.digestsEqual(DIGEST_A, DIGEST_B));
        assertFalse(OfflineBundleDiff.digestsEqual(DIGEST_A, "invalid"));
    }

    @Test
    public void formatAndParseManifestFailClosedOnPoisonedDuplicateIds() {
        Map<String, String> input = new HashMap<String, String>();
        input.put("zeta", DIGEST_B);
        input.put("alpha", DIGEST_A);
        String formatted = OfflineBundleDiff.formatManifest(input);
        assertEquals("alpha\t" + DIGEST_A + "\nzeta\t" + DIGEST_B + "\n", formatted);
        assertEquals(input, OfflineBundleDiff.parseManifest(formatted));

        // Conflicting duplicate entries for "alpha" poison it so it is dropped and re-fetched.
        String poisoned = "alpha\t" + DIGEST_A + "\r\n"
                + "bad line without tab\n"
                + "alpha\t" + DIGEST_B + "\n"
                + "alpha\t" + DIGEST_A + "\n"
                + "beta\t" + DIGEST_C + "\n";
        Map<String, String> parsed = OfflineBundleDiff.parseManifest(poisoned);
        assertEquals(Collections.singletonMap("beta", DIGEST_C), parsed);

        try {
            OfflineBundleDiff.formatManifest(Collections.singletonMap("../evil", DIGEST_A));
            fail("Expected IllegalArgumentException for invalid module ID");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("Invalid offline module ID"));
        }
    }

    @Test
    public void planPartitionsUnchangedStaleMissingAndRemovedModules() {
        OfflineBundleDiff.RefreshPlan empty = OfflineBundleDiff.emptyPlan();
        assertTrue(empty.isUpToDate());
        assertFalse(empty.hasDownloads());
        assertFalse(empty.hasChanges());
        assertEquals("up to date (0 modules)", empty.formatSummary());

        Map<String, String> installed = new HashMap<String, String>();
        installed.put("keep-me", DIGEST_A);
        installed.put("stale-me", DIGEST_A);
        installed.put("old-app", DIGEST_A);
        installed.put("corrupt", "not-hex");

        Map<String, String> remote = new HashMap<String, String>();
        remote.put("keep-me", DIGEST_A);
        remote.put("stale-me", DIGEST_B);
        remote.put("new-app", DIGEST_C);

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
        assertEquals(Collections.singleton("new-app"), plan.missing());
        assertEquals(
                "download 2 (1 new, 1 stale), remove 1, keep 1",
                plan.formatSummary());
        assertEquals(OfflineBundleDiff.ModuleState.UNCHANGED, plan.stateOf("keep-me"));
        assertEquals(OfflineBundleDiff.ModuleState.STALE, plan.stateOf("stale-me"));
        assertEquals(OfflineBundleDiff.ModuleState.MISSING, plan.stateOf("new-app"));
        assertEquals(OfflineBundleDiff.ModuleState.REMOVED, plan.stateOf("old-app"));
        assertNull(plan.stateOf("unknown"));
    }

    @Test
    public void applyOutcomesAndMergeManifestPreserveValidEntriesAndDropErrors() {
        Map<String, String> current = new HashMap<String, String>();
        current.put("keep", DIGEST_A);
        current.put("drop-me", DIGEST_A);
        current.put("bad-entry", "short");

        OfflineBundleDiff.RefreshOutcome okUpdate = new OfflineBundleDiff.RefreshOutcome(
                "added", OfflineBundleDiff.ModuleState.UNCHANGED, DIGEST_B, DIGEST_B, null);
        OfflineBundleDiff.RefreshOutcome failedUpdate = new OfflineBundleDiff.RefreshOutcome(
                "failed", OfflineBundleDiff.ModuleState.STALE, DIGEST_A, DIGEST_B, "network timeout");
        OfflineBundleDiff.RefreshOutcome removedOutcome = new OfflineBundleDiff.RefreshOutcome(
                "drop-me", OfflineBundleDiff.ModuleState.REMOVED, null, null, null);

        assertTrue(okUpdate.isUpToDate());
        assertTrue(okUpdate.hasRetainedModule());
        assertFalse(failedUpdate.isUpToDate());
        assertTrue(failedUpdate.hasError());

        Map<String, String> afterOutcomes = OfflineBundleDiff.applyOutcomes(
                current,
                Arrays.asList(okUpdate, failedUpdate, removedOutcome),
                Collections.<String>emptySet());
        assertEquals(DIGEST_A, afterOutcomes.get("keep"));
        assertEquals(DIGEST_B, afterOutcomes.get("added"));
        assertFalse(afterOutcomes.containsKey("drop-me"));
        assertFalse(afterOutcomes.containsKey("failed"));
        assertFalse(afterOutcomes.containsKey("bad-entry"));

        Map<String, String> merged = OfflineBundleDiff.mergeManifest(
                afterOutcomes,
                Collections.singletonMap("gamma", DIGEST_C),
                Collections.singleton("keep"));
        assertEquals(2, merged.size());
        assertEquals(DIGEST_B, merged.get("added"));
        assertEquals(DIGEST_C, merged.get("gamma"));
        assertFalse(merged.containsKey("keep"));
    }
}
