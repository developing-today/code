package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.Map;
import org.junit.Test;

/** Additive JUnit 4 tests for {@link OfflineBundleDiff} (Refs #14941). */
public final class OfflineBundleDiff2222zTest {

    @Test
    public void sha256HelpersAndManifestRoundTripWithConflictPoisoning() {
        byte[] payload = "roc-wasm-v1".getBytes(StandardCharsets.UTF_8);
        String digest = OfflineBundleDiff.sha256Hex(payload);
        assertTrue(OfflineBundleDiff.isValidDigest(digest));
        assertTrue(OfflineBundleDiff.matchesDigest(payload, digest));
        assertEquals(digest, OfflineBundleDiff.normalizeDigest("  " + digest.toUpperCase() + "\n"));
        assertNull(OfflineBundleDiff.normalizeDigest("not-a-digest"));

        String otherDigest = OfflineBundleDiff.sha256Hex("roc-wasm-v2".getBytes(StandardCharsets.UTF_8));
        Map<String, String> input = new LinkedHashMap<String, String>();
        input.put("zeta", otherDigest);
        input.put("alpha", digest);

        String tsv = OfflineBundleDiff.formatManifest(input);
        assertEquals("alpha\t" + digest + "\nzeta\t" + otherDigest + "\n", tsv);
        assertEquals(input, OfflineBundleDiff.parseManifest(tsv));

        // Duplicate conflicting ID must fail closed by dropping the poisoned key.
        String poisoned = "alpha\t" + digest + "\nalpha\t" + otherDigest + "\nzeta\t" + otherDigest + "\n";
        Map<String, String> parsed = OfflineBundleDiff.parseManifest(poisoned);
        assertFalse(parsed.containsKey("alpha"));
        assertEquals(otherDigest, parsed.get("zeta"));
    }

    @Test
    public void planPartitionsUnchangedStaleMissingAndRemovedModules() {
        String d1 = OfflineBundleDiff.sha256Hex("m1".getBytes(StandardCharsets.UTF_8));
        String d2Old = OfflineBundleDiff.sha256Hex("m2-old".getBytes(StandardCharsets.UTF_8));
        String d2New = OfflineBundleDiff.sha256Hex("m2-new".getBytes(StandardCharsets.UTF_8));
        String d3 = OfflineBundleDiff.sha256Hex("m3".getBytes(StandardCharsets.UTF_8));
        String d4 = OfflineBundleDiff.sha256Hex("m4".getBytes(StandardCharsets.UTF_8));

        Map<String, String> installed = new LinkedHashMap<String, String>();
        installed.put("keep", d1);
        installed.put("stale", d2Old);
        installed.put("drop", d4);

        Map<String, String> remote = new LinkedHashMap<String, String>();
        remote.put("keep", d1);
        remote.put("stale", d2New);
        remote.put("fresh", d3);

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
        assertEquals(OfflineBundleDiff.ModuleState.REMOVED, plan.stateOf("drop"));
        assertNull(plan.stateOf("unknown"));
        assertEquals("download 2 (1 new, 1 stale), remove 1, keep 1", plan.formatSummary());

        assertTrue(OfflineBundleDiff.emptyPlan().isUpToDate());
        assertEquals("up to date (0 modules)", OfflineBundleDiff.emptyPlan().formatSummary());
    }

    @Test
    public void applyOutcomesAndMergeManifestFailClosedOnErrorsAndInvalidUpdates() {
        String d1 = OfflineBundleDiff.sha256Hex("one".getBytes(StandardCharsets.UTF_8));
        String d2 = OfflineBundleDiff.sha256Hex("two".getBytes(StandardCharsets.UTF_8));

        Map<String, String> current = new LinkedHashMap<String, String>();
        current.put("app-a", d1);
        current.put("app-b", d1);

        OfflineBundleDiff.RefreshOutcome okUpdate = new OfflineBundleDiff.RefreshOutcome(
                "app-a", OfflineBundleDiff.ModuleState.UNCHANGED, d2, d2, null);
        OfflineBundleDiff.RefreshOutcome failedOutcome = new OfflineBundleDiff.RefreshOutcome(
                "app-b", OfflineBundleDiff.ModuleState.UNCHANGED, d2, d2, "network error");
        assertTrue(okUpdate.isUpToDate());
        assertTrue(okUpdate.hasRetainedModule());
        assertTrue(failedOutcome.hasError());
        assertFalse(failedOutcome.isUpToDate());

        Map<String, String> applied = OfflineBundleDiff.applyOutcomes(
                current, Arrays.asList(okUpdate, failedOutcome), Collections.singleton("app-b"));
        assertEquals(Collections.singletonMap("app-a", d2), applied);

        Map<String, String> merged = OfflineBundleDiff.mergeManifest(
                current, Collections.singletonMap("app-c", d2), Collections.singleton("app-a"));
        assertFalse(merged.containsKey("app-a"));
        assertEquals(d1, merged.get("app-b"));
        assertEquals(d2, merged.get("app-c"));

        try {
            OfflineBundleDiff.mergeManifest(current, Collections.singletonMap("app-c", "bad"), null);
            fail("Expected IllegalArgumentException for invalid update digest");
        } catch (IllegalArgumentException expected) {
            // Expected.
        }
    }
}
