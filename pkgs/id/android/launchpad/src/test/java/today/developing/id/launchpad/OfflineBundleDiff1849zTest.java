package today.developing.id.launchpad;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;
import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/** Pure-JVM JUnit 4 tests for {@link OfflineBundleDiff} manifests, differential plans, and outcomes. */
public final class OfflineBundleDiff1849zTest {

    private static String digestOf(String text) {
        return OfflineBundleDiff.sha256Hex(text.getBytes(StandardCharsets.UTF_8));
    }

    @Test
    public void sha256ValidationNormalizationAndMatching() {
        byte[] payload = "wasm-module-v1".getBytes(StandardCharsets.UTF_8);
        String hex = OfflineBundleDiff.sha256Hex(payload);

        assertEquals(64, hex.length());
        assertTrue(OfflineBundleDiff.isValidDigest(hex));
        assertTrue(OfflineBundleDiff.matchesDigest(payload, hex));
        assertFalse(OfflineBundleDiff.matchesDigest("other".getBytes(StandardCharsets.UTF_8), hex));
        assertEquals(hex, OfflineBundleDiff.normalizeDigest("  " + hex.toUpperCase() + "\n"));
        assertNull(OfflineBundleDiff.normalizeDigest("not-a-digest"));
        assertNull(OfflineBundleDiff.normalizeDigest(null));
    }

    @Test
    public void formatAndParseManifestRoundTripAndPoisonConflictingDuplicates() {
        String dAlpha = digestOf("alpha-v1");
        String dBeta = digestOf("beta-v1");
        String dBetaAlt = digestOf("beta-v2");

        Map<String, String> input = new HashMap<String, String>();
        input.put("beta", dBeta);
        input.put("alpha", dAlpha);

        String formatted = OfflineBundleDiff.formatManifest(input);
        assertEquals("alpha\t" + dAlpha + "\nbeta\t" + dBeta + "\n", formatted);
        assertEquals(input, OfflineBundleDiff.parseManifest(formatted));

        // Conflicting duplicate IDs fail closed by dropping the poisoned ID.
        String poisonedText = "alpha\t" + dAlpha + "\r\n"
                + "beta\t" + dBeta + "\n"
                + "beta\t" + dBetaAlt + "\n"
                + "malformed-line\n";
        Map<String, String> parsed = OfflineBundleDiff.parseManifest(poisonedText);
        assertEquals(1, parsed.size());
        assertEquals(dAlpha, parsed.get("alpha"));
        assertFalse(parsed.containsKey("beta"));
    }

    @Test
    public void planPartitionsUnchangedStaleMissingAndRemovedModules() {
        String dKeep = digestOf("keep-v1");
        String dOld = digestOf("stale-v1");
        String dNew = digestOf("stale-v2");
        String dFresh = digestOf("fresh-v1");
        String dRemoved = digestOf("removed-v1");

        Map<String, String> installed = new HashMap<String, String>();
        installed.put("keep", dKeep);
        installed.put("stale-app", dOld);
        installed.put("old-app", dRemoved);

        Map<String, String> remote = new HashMap<String, String>();
        remote.put("keep", dKeep);
        remote.put("stale-app", dNew);
        remote.put("new-app", dFresh);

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

        assertEquals(Collections.singleton("new-app"), plan.missing());
        assertEquals(OfflineBundleDiff.ModuleState.UNCHANGED, plan.stateOf("keep"));
        assertEquals(OfflineBundleDiff.ModuleState.STALE, plan.stateOf("stale-app"));
        assertEquals(OfflineBundleDiff.ModuleState.MISSING, plan.stateOf("new-app"));
        assertEquals(OfflineBundleDiff.ModuleState.REMOVED, plan.stateOf("old-app"));
        assertNull(plan.stateOf("unknown"));
        assertEquals("download 2 (1 new, 1 stale), remove 1, keep 1", plan.formatSummary());

        OfflineBundleDiff.RefreshPlan empty = OfflineBundleDiff.emptyPlan();
        assertTrue(empty.isUpToDate());
        assertEquals("up to date (0 modules)", empty.formatSummary());
    }

    @Test
    public void applyOutcomesAndMergeManifestPreserveValidEntriesAndDropErrors() {
        String dKeep = digestOf("keep");
        String dUpdated = digestOf("updated");
        String dRemoved = digestOf("removed");

        Map<String, String> current = new HashMap<String, String>();
        current.put("keep", dKeep);
        current.put("drop-me", dRemoved);

        OfflineBundleDiff.RefreshOutcome okUpdate = new OfflineBundleDiff.RefreshOutcome(
                "fresh", OfflineBundleDiff.ModuleState.UNCHANGED, dUpdated, dUpdated, null);
        OfflineBundleDiff.RefreshOutcome failedUpdate = new OfflineBundleDiff.RefreshOutcome(
                "broken", OfflineBundleDiff.ModuleState.STALE, dKeep, dUpdated, "network timeout");
        assertTrue(okUpdate.isUpToDate());
        assertTrue(okUpdate.hasRetainedModule());
        assertTrue(failedUpdate.hasError());
        assertFalse(failedUpdate.isUpToDate());

        Map<String, String> next = OfflineBundleDiff.applyOutcomes(
                current,
                Arrays.asList(okUpdate, failedUpdate),
                Collections.singleton("drop-me"));
        assertEquals(2, next.size());
        assertEquals(dKeep, next.get("keep"));
        assertEquals(dUpdated, next.get("fresh"));
        assertFalse(next.containsKey("drop-me"));
        assertFalse(next.containsKey("broken"));

        Set<String> removals = new HashSet<String>(Collections.singletonList("keep"));
        Map<String, String> merged = OfflineBundleDiff.mergeManifest(
                next,
                Collections.singletonMap("added", dKeep),
                removals);
        assertEquals(2, merged.size());
        assertEquals(dUpdated, merged.get("fresh"));
        assertEquals(dKeep, merged.get("added"));
        assertFalse(merged.containsKey("keep"));
    }
}
