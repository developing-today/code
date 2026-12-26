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

/** Pure-JVM JUnit 4 tests for {@link OfflineBundleDiff} manifest and refresh planning invariants. */
public final class OfflineBundleDiff1341zTest {

    private static String repeatHex(char c) {
        StringBuilder sb = new StringBuilder(64);
        for (int i = 0; i < 64; i++) sb.append(c);
        return sb.toString();
    }

    @Test
    public void parseManifestPoisonsConflictingDuplicatesAndIgnoresMalformedLines() {
        String d1 = repeatHex('a');
        String d2 = repeatHex('b');
        String d3 = repeatHex('c');

        String raw = ""
                + "alpha\t" + d1 + "\r\n"
                + "alpha\t" + d1 + "\n"          // identical duplicate is allowed
                + "beta\t" + d1 + "\n"
                + "beta\t" + d2 + "\n"           // conflicting duplicate poisons beta
                + "beta\t" + d1 + "\n"           // stays poisoned
                + "gamma\t" + d3 + "\n"
                + "malformed-no-tab\n"
                + "too\tmany\ttabs\n"
                + "bad-digest\tnothex\n";

        Map<String, String> parsed = OfflineBundleDiff.parseManifest(raw);
        assertEquals(2, parsed.size());
        assertEquals(d1, parsed.get("alpha"));
        assertEquals(d3, parsed.get("gamma"));
        assertFalse(parsed.containsKey("beta"));

        String formatted = OfflineBundleDiff.formatManifest(parsed);
        assertEquals("alpha\t" + d1 + "\ngamma\t" + d3 + "\n", formatted);
    }

    @Test
    public void planPartitionsUnchangedStaleMissingAndRemovedDeterministically() {
        String d1 = repeatHex('1');
        String d2 = repeatHex('2');
        String d3 = repeatHex('3');
        String d4 = repeatHex('4');

        Map<String, String> installed = new HashMap<String, String>();
        installed.put("same", d1);
        installed.put("stale-app", d2);
        installed.put("old-app", d3);
        installed.put("corrupt-local", "not-a-digest"); // ignored (fail-closed)

        Map<String, String> remote = new HashMap<String, String>();
        remote.put("same", d1);
        remote.put("stale-app", d4);
        remote.put("new-app", d3);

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
        assertEquals(OfflineBundleDiff.ModuleState.UNCHANGED, plan.stateOf("same"));
        assertEquals(OfflineBundleDiff.ModuleState.STALE, plan.stateOf("stale-app"));
        assertEquals(OfflineBundleDiff.ModuleState.MISSING, plan.stateOf("new-app"));
        assertEquals(OfflineBundleDiff.ModuleState.REMOVED, plan.stateOf("old-app"));
        assertNull(plan.stateOf("unknown"));
        assertEquals("download 2 (1 new, 1 stale), remove 1, keep 1", plan.formatSummary());
    }

    @Test
    public void applyOutcomesAndMergeManifestFailClosedOnErrorsAndNormalizeDigests() {
        String d1 = repeatHex('a');
        String d2 = repeatHex('b');
        String d3 = repeatHex('c');

        Map<String, String> base = new HashMap<String, String>();
        base.put("keep", d1);
        base.put("drop", d2);

        OfflineBundleDiff.RefreshOutcome okUpdate = new OfflineBundleDiff.RefreshOutcome(
                "added", OfflineBundleDiff.ModuleState.UNCHANGED, d3, d3, null);
        OfflineBundleDiff.RefreshOutcome errored = new OfflineBundleDiff.RefreshOutcome(
                "failed", OfflineBundleDiff.ModuleState.STALE, d1, d2, "network");
        OfflineBundleDiff.RefreshOutcome removed = new OfflineBundleDiff.RefreshOutcome(
                "drop", OfflineBundleDiff.ModuleState.REMOVED, null, null, null);

        assertTrue(okUpdate.isUpToDate());
        assertTrue(okUpdate.hasRetainedModule());
        assertTrue(errored.hasError());
        assertFalse(errored.isUpToDate());

        Map<String, String> next = OfflineBundleDiff.applyOutcomes(
                base, Arrays.asList(okUpdate, errored, removed), Collections.<String>emptySet());
        assertEquals(2, next.size());
        assertEquals(d1, next.get("keep"));
        assertEquals(d3, next.get("added"));
        assertFalse(next.containsKey("drop"));
        assertFalse(next.containsKey("failed"));

        Map<String, String> merged = OfflineBundleDiff.mergeManifest(
                next,
                Collections.singletonMap("keep", d2),
                new HashSet<String>(Collections.singletonList("added")));
        assertEquals(Collections.singletonMap("keep", d2), merged);

        assertEquals(d1, OfflineBundleDiff.normalizeDigest("  " + d1.toUpperCase() + "\n"));
        assertNull(OfflineBundleDiff.normalizeDigest("short"));
        byte[] payload = "wasm-bytes".getBytes(StandardCharsets.UTF_8);
        String computed = OfflineBundleDiff.sha256Hex(payload);
        assertTrue(OfflineBundleDiff.matchesDigest(payload, computed));
        assertFalse(OfflineBundleDiff.matchesDigest(payload, d1));
        assertTrue(OfflineBundleDiff.emptyPlan().isUpToDate());
    }
}
