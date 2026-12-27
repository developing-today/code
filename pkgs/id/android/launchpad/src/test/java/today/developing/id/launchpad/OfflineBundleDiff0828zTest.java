package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.Map;
import org.junit.Test;

/** Edge-case regression tests for {@link OfflineBundleDiff}. Refs #20785, #20792. */
public final class OfflineBundleDiff0828zTest {

    private static final String D1 =
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    private static final String D2 =
            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    private static final String D3 =
            "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

    @Test
    public void sha256AndDigestNormalizationValidateAndCompareSafely() {
        byte[] payload = "wasm-bytes".getBytes(StandardCharsets.UTF_8);
        String digest = OfflineBundleDiff.sha256Hex(payload);
        assertTrue(OfflineBundleDiff.isValidDigest(digest));
        assertTrue(OfflineBundleDiff.matchesDigest(payload, digest));
        assertFalse(OfflineBundleDiff.matchesDigest("other".getBytes(StandardCharsets.UTF_8), digest));
        assertEquals(D1, OfflineBundleDiff.normalizeDigest("  " + D1.toUpperCase() + "\n"));
        assertNull(OfflineBundleDiff.normalizeDigest("not-a-digest"));
        assertFalse(OfflineBundleDiff.digestsEqual(D1, "short"));
    }

    @Test
    public void parseManifestPoisonsConflictingDuplicatesAndIgnoresMalformedLines() {
        String raw = "alpha\t" + D1 + "\n"
                + "bad line without tab\n"
                + "beta\t" + D1 + "\r\n"
                + "beta\t" + D2 + "\n"
                + "gamma\t" + D3 + "\n"
                + "gamma\t" + D3 + "\n";
        Map<String, String> parsed = OfflineBundleDiff.parseManifest(raw);
        assertEquals(2, parsed.size());
        assertEquals(D1, parsed.get("alpha"));
        assertEquals(D3, parsed.get("gamma"));
        assertFalse(parsed.containsKey("beta"));

        String formatted = OfflineBundleDiff.formatManifest(parsed);
        assertEquals("alpha\t" + D1 + "\ngamma\t" + D3 + "\n", formatted);
    }

    @Test
    public void planPartitionsUnchangedStaleMissingAndRemovedModules() {
        Map<String, String> installed = new HashMap<String, String>();
        installed.put("keep", D1);
        installed.put("stale", D1);
        installed.put("old", D2);
        installed.put("corrupt-local", "not-valid-hex");

        Map<String, String> remote = new HashMap<String, String>();
        remote.put("keep", D1);
        remote.put("stale", D2);
        remote.put("fresh", D3);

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
        assertEquals(OfflineBundleDiff.ModuleState.REMOVED, plan.stateOf("old"));
        assertNull(plan.stateOf("unknown"));
        assertEquals("download 2 (1 new, 1 stale), remove 1, keep 1", plan.formatSummary());

        assertTrue(OfflineBundleDiff.emptyPlan().isUpToDate());
        assertEquals("up to date (0 modules)", OfflineBundleDiff.emptyPlan().formatSummary());
    }

    @Test
    public void applyOutcomesAndMergeManifestFailClosedOnErrorsAndInvalidUpdates() {
        Map<String, String> current = new HashMap<String, String>();
        current.put("keep", D1);
        current.put("drop", D2);

        OfflineBundleDiff.RefreshOutcome okUpdate = new OfflineBundleDiff.RefreshOutcome(
                "added", OfflineBundleDiff.ModuleState.UNCHANGED, D3, D3, null);
        OfflineBundleDiff.RefreshOutcome errOutcome = new OfflineBundleDiff.RefreshOutcome(
                "failed", OfflineBundleDiff.ModuleState.UNCHANGED, D3, D3, "network error");
        OfflineBundleDiff.RefreshOutcome removedOutcome = new OfflineBundleDiff.RefreshOutcome(
                "drop", OfflineBundleDiff.ModuleState.REMOVED, null, null, null);

        assertTrue(okUpdate.isUpToDate());
        assertTrue(okUpdate.hasRetainedModule());
        assertTrue(errOutcome.hasError());

        Map<String, String> next = OfflineBundleDiff.applyOutcomes(
                current, Arrays.asList(okUpdate, errOutcome, removedOutcome), Collections.<String>emptySet());
        assertEquals(2, next.size());
        assertEquals(D1, next.get("keep"));
        assertEquals(D3, next.get("added"));
        assertFalse(next.containsKey("failed"));
        assertFalse(next.containsKey("drop"));

        Map<String, String> merged = OfflineBundleDiff.mergeManifest(
                Collections.singletonMap("keep", D1),
                Collections.singletonMap("fresh", D2),
                Collections.singleton("keep"));
        assertEquals(Collections.singletonMap("fresh", D2), merged);

        try {
            OfflineBundleDiff.mergeManifest(
                    Collections.<String, String>emptyMap(),
                    Collections.singletonMap("fresh", "bad-digest"),
                    null);
            fail("Expected IllegalArgumentException for invalid update digest");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("Invalid SHA-256"));
        }
    }
}
