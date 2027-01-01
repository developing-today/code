package today.developing.id.launchpad;

import org.junit.Test;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.Map;
import java.util.Set;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/**
 * JVM unit tests for {@link OfflineBundleDiff} manifest formatting/parsing,
 * differential refresh planning, and outcome application (Refs #11820).
 */
public final class OfflineBundleDiff20261230_0728zTest {

    private static String repeatHex(char c) {
        StringBuilder sb = new StringBuilder(64);
        for (int i = 0; i < 64; i++) {
            sb.append(c);
        }
        return sb.toString();
    }

    @Test
    public void digestValidationNormalizationAndMatchingWork() {
        String digestA = repeatHex('a');
        String digestUpper = digestA.toUpperCase();

        assertTrue(OfflineBundleDiff.isValidDigest(digestA));
        assertFalse(OfflineBundleDiff.isValidDigest(digestUpper));
        assertFalse(OfflineBundleDiff.isValidDigest(null));
        assertFalse(OfflineBundleDiff.isValidDigest("abcd"));

        assertEquals(digestA, OfflineBundleDiff.normalizeDigest("  " + digestUpper + "\n"));
        assertNull(OfflineBundleDiff.normalizeDigest("not-a-digest"));
        assertNull(OfflineBundleDiff.normalizeDigest(null));

        byte[] payload = "roc-offline-module".getBytes(StandardCharsets.UTF_8);
        String computed = OfflineBundleDiff.sha256Hex(payload);
        assertTrue(OfflineBundleDiff.isValidDigest(computed));
        assertTrue(OfflineBundleDiff.matchesDigest(payload, computed));
        assertFalse(OfflineBundleDiff.matchesDigest(payload, digestA));
        assertFalse(OfflineBundleDiff.matchesDigest(null, computed));
    }

    @Test
    public void parseManifestPoisonsConflictingDuplicateIdsAndIgnoresMalformedLines() {
        String digestA = repeatHex('a');
        String digestB = repeatHex('b');
        String digestC = repeatHex('c');

        String manifest = "alpha\t" + digestA + "\n"
                + "beta\t" + digestB + "\r\n"
                + "beta\t" + digestC + "\n"
                + "malformed-line-no-tab\n"
                + "extra\t" + digestA + "\tgarbage\n"
                + "gamma\t" + digestC + "\n"
                + "gamma\t" + digestC + "\n";

        Map<String, String> parsed = OfflineBundleDiff.parseManifest(manifest);
        assertEquals(2, parsed.size());
        assertEquals(digestA, parsed.get("alpha"));
        assertEquals(digestC, parsed.get("gamma"));
        assertFalse(parsed.containsKey("beta"));

        String formatted = OfflineBundleDiff.formatManifest(parsed);
        assertEquals("alpha\t" + digestA + "\ngamma\t" + digestC + "\n", formatted);
    }

    @Test
    public void planPartitionsUnchangedStaleMissingAndRemovedDeterministically() {
        String d1 = repeatHex('1');
        String d2 = repeatHex('2');
        String d3 = repeatHex('3');
        String d4 = repeatHex('4');

        Map<String, String> installed = new LinkedHashMap<String, String>();
        installed.put("keep", d1);
        installed.put("stale", d2);
        installed.put("orphan", d3);
        installed.put("corrupt", "bad-digest");

        Map<String, String> remote = new LinkedHashMap<String, String>();
        remote.put("keep", d1);
        remote.put("stale", d4);
        remote.put("fresh", d3);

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

        assertEquals(Collections.singleton("fresh"), plan.missing());
        assertEquals(OfflineBundleDiff.ModuleState.UNCHANGED, plan.stateOf("keep"));
        assertEquals(OfflineBundleDiff.ModuleState.STALE, plan.stateOf("stale"));
        assertEquals(OfflineBundleDiff.ModuleState.MISSING, plan.stateOf("fresh"));
        assertEquals(OfflineBundleDiff.ModuleState.REMOVED, plan.stateOf("orphan"));
        assertNull(plan.stateOf("unknown"));
        assertNull(plan.stateOf(null));
        assertEquals(
                "download 2 (1 new, 1 stale), remove 1, keep 1",
                plan.formatSummary());

        OfflineBundleDiff.RefreshPlan empty = OfflineBundleDiff.emptyPlan();
        assertTrue(empty.isUpToDate());
        assertEquals("up to date (0 modules)", empty.formatSummary());
    }

    @Test
    public void applyOutcomesAndMergeManifestFailClosedOnErrorsAndInvalidEntries() {
        String d1 = repeatHex('1');
        String d2 = repeatHex('2');
        String d3 = repeatHex('3');

        Map<String, String> current = new LinkedHashMap<String, String>();
        current.put("keep", d1);
        current.put("drop", d2);
        current.put("corrupt", "short");

        OfflineBundleDiff.RefreshOutcome okUpdate = new OfflineBundleDiff.RefreshOutcome(
                "added", OfflineBundleDiff.ModuleState.UNCHANGED, d3, d3, null);
        OfflineBundleDiff.RefreshOutcome failedUpdate = new OfflineBundleDiff.RefreshOutcome(
                "failed", OfflineBundleDiff.ModuleState.UNCHANGED, d3, d3, "network timeout");
        OfflineBundleDiff.RefreshOutcome removedOutcome = new OfflineBundleDiff.RefreshOutcome(
                "keep", OfflineBundleDiff.ModuleState.REMOVED, null, null, null);

        assertTrue(okUpdate.isUpToDate());
        assertTrue(okUpdate.hasRetainedModule());
        assertTrue(failedUpdate.hasError());
        assertFalse(failedUpdate.isUpToDate());

        Set<String> removedIds = new LinkedHashSet<String>(Collections.singletonList("drop"));
        Map<String, String> next = OfflineBundleDiff.applyOutcomes(
                current,
                Arrays.asList(okUpdate, failedUpdate, removedOutcome),
                removedIds);
        assertEquals(Collections.singletonMap("added", d3), next);

        Map<String, String> merged = OfflineBundleDiff.mergeManifest(
                current,
                Collections.singletonMap("fresh", d3),
                Collections.singleton("drop"));
        assertEquals(2, merged.size());
        assertEquals(d1, merged.get("keep"));
        assertEquals(d3, merged.get("fresh"));
        assertFalse(merged.containsKey("drop"));
        assertFalse(merged.containsKey("corrupt"));
    }
}
