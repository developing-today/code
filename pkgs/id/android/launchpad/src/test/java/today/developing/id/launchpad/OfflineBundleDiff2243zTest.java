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
import static org.junit.Assert.fail;

/**
 * Pure JVM unit tests for {@link OfflineBundleDiff} digest verification,
 * manifest parsing/poisoning, differential refresh planning, and outcome
 * application (Refs #20785, #20792).
 */
public final class OfflineBundleDiff2243zTest {
    private static final String HASH_A =
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    private static final String HASH_B =
            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    private static final String HASH_C =
            "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

    @Test
    public void sha256AndNormalizeDigestValidateExactHexBounds() {
        byte[] payload = "super-roc-wasm".getBytes(StandardCharsets.UTF_8);
        String computed = OfflineBundleDiff.sha256Hex(payload);
        assertTrue(OfflineBundleDiff.isValidDigest(computed));
        assertTrue(OfflineBundleDiff.matchesDigest(payload, computed));
        assertFalse(OfflineBundleDiff.matchesDigest(payload, HASH_A));
        assertFalse(OfflineBundleDiff.matchesDigest(null, computed));

        assertEquals(HASH_A, OfflineBundleDiff.normalizeDigest("  " + HASH_A.toUpperCase() + "\n"));
        assertNull(OfflineBundleDiff.normalizeDigest("not-a-sha256"));
        assertNull(OfflineBundleDiff.normalizeDigest(null));
    }

    @Test
    public void parseManifestPoisonsConflictingDuplicatesAndIgnoresMalformedLines() {
        String raw = ""
                + "alpha\t" + HASH_A + "\r\n"
                + "malformed-line-without-tab\n"
                + "extra\t" + HASH_A + "\ttrailing\n"
                + "beta\t" + HASH_B + "\n"
                + "beta\t" + HASH_C + "\n"
                + "gamma\t" + HASH_C + "\n"
                + "gamma\t" + HASH_C + "\n";

        Map<String, String> parsed = OfflineBundleDiff.parseManifest(raw);
        assertEquals(2, parsed.size());
        assertEquals(HASH_A, parsed.get("alpha"));
        assertEquals(HASH_C, parsed.get("gamma"));
        assertFalse(parsed.containsKey("beta"));

        String formatted = OfflineBundleDiff.formatManifest(parsed);
        assertEquals("alpha\t" + HASH_A + "\ngamma\t" + HASH_C + "\n", formatted);
    }

    @Test
    public void planPartitionsModulesAndFormatsDeterministicSummaries() {
        Map<String, String> installed = new HashMap<String, String>();
        installed.put("keep-me", HASH_A);
        installed.put("stale-app", HASH_A);
        installed.put("old-app", HASH_B);
        installed.put("corrupt-local", "bad-digest");

        Map<String, String> remote = new HashMap<String, String>();
        remote.put("keep-me", HASH_A);
        remote.put("stale-app", HASH_B);
        remote.put("new-app", HASH_C);
        remote.put("corrupt-local", HASH_C);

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
        assertEquals(new HashSet<String>(Arrays.asList("corrupt-local", "new-app")), plan.missing());
        assertEquals(OfflineBundleDiff.ModuleState.UNCHANGED, plan.stateOf("keep-me"));
        assertEquals(OfflineBundleDiff.ModuleState.STALE, plan.stateOf("stale-app"));
        assertEquals(OfflineBundleDiff.ModuleState.MISSING, plan.stateOf("new-app"));
        assertEquals(OfflineBundleDiff.ModuleState.REMOVED, plan.stateOf("old-app"));
        assertNull(plan.stateOf("unknown"));
        assertEquals(
                "download 3 (2 new, 1 stale), remove 1, keep 1",
                plan.formatSummary());

        assertTrue(OfflineBundleDiff.emptyPlan().isUpToDate());
        assertEquals("up to date (0 modules)", OfflineBundleDiff.emptyPlan().formatSummary());
    }

    @Test
    public void applyOutcomesAndMergeManifestFailClosedOnErrorsAndBadUpdates() {
        Map<String, String> base = new HashMap<String, String>();
        base.put("alpha", HASH_A);
        base.put("beta", HASH_B);

        OfflineBundleDiff.RefreshOutcome okUpdate = new OfflineBundleDiff.RefreshOutcome(
                "gamma", OfflineBundleDiff.ModuleState.UNCHANGED, HASH_C, HASH_C, null);
        OfflineBundleDiff.RefreshOutcome errored = new OfflineBundleDiff.RefreshOutcome(
                "alpha", OfflineBundleDiff.ModuleState.UNCHANGED, HASH_C, HASH_C, "network timeout");
        OfflineBundleDiff.RefreshOutcome removed = new OfflineBundleDiff.RefreshOutcome(
                "beta", OfflineBundleDiff.ModuleState.REMOVED, null, null, null);

        assertTrue(okUpdate.isUpToDate());
        assertTrue(okUpdate.hasRetainedModule());
        assertTrue(errored.hasError());
        assertFalse(errored.isUpToDate());

        Map<String, String> next = OfflineBundleDiff.applyOutcomes(
                base, Arrays.asList(okUpdate, errored, removed), Collections.<String>emptySet());
        assertEquals(2, next.size());
        assertEquals(HASH_A, next.get("alpha"));
        assertEquals(HASH_C, next.get("gamma"));
        assertFalse(next.containsKey("beta"));

        Map<String, String> merged = OfflineBundleDiff.mergeManifest(
                base,
                Collections.singletonMap("delta", HASH_C),
                Collections.singleton("alpha"));
        assertEquals(2, merged.size());
        assertEquals(HASH_B, merged.get("beta"));
        assertEquals(HASH_C, merged.get("delta"));

        try {
            OfflineBundleDiff.mergeManifest(
                    base, Collections.singletonMap("bad", "not-hex"), null);
            fail("Expected IllegalArgumentException for invalid update digest");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("bad"));
        }
    }
}
