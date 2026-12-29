package today.developing.id.launchpad;

import org.junit.Test;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;

import static org.junit.Assert.*;

/**
 * Pure JVM regression tests for {@link OfflineBundleDiff} manifest parsing,
 * differential refresh planning, and fail-closed outcome application.
 */
public final class OfflineBundleDiff0244zTest {
    private static String repeatChar(char c, int count) {
        StringBuilder sb = new StringBuilder(count);
        for (int i = 0; i < count; i++) sb.append(c);
        return sb.toString();
    }

    private static final String DIGEST_A = repeatChar('a', 64);
    private static final String DIGEST_B = repeatChar('b', 64);
    private static final String DIGEST_C = repeatChar('c', 64);
    private static final String DIGEST_D = repeatChar('d', 64);

    @Test
    public void digestValidationNormalizationAndSha256Matching() {
        assertEquals("digests.tsv", OfflineBundleDiff.MANIFEST_FILE);
        assertTrue(OfflineBundleDiff.isValidDigest(DIGEST_A));
        assertFalse(OfflineBundleDiff.isValidDigest(null));
        assertFalse(OfflineBundleDiff.isValidDigest(DIGEST_A.toUpperCase()));
        assertFalse(OfflineBundleDiff.isValidDigest(repeatChar('a', 63)));
        assertFalse(OfflineBundleDiff.isValidDigest(repeatChar('g', 64)));

        assertEquals(DIGEST_A, OfflineBundleDiff.normalizeDigest("  " + DIGEST_A.toUpperCase() + "\t\n"));
        assertNull(OfflineBundleDiff.normalizeDigest("not-a-digest"));
        assertNull(OfflineBundleDiff.normalizeDigest(null));

        byte[] payload = "launchpad-wasm-payload".getBytes(StandardCharsets.UTF_8);
        String computed = OfflineBundleDiff.sha256Hex(payload);
        assertTrue(OfflineBundleDiff.isValidDigest(computed));
        assertTrue(OfflineBundleDiff.matchesDigest(payload, computed));
        assertFalse(OfflineBundleDiff.matchesDigest(payload, DIGEST_A));
        assertFalse(OfflineBundleDiff.matchesDigest(null, computed));
        assertTrue(OfflineBundleDiff.digestsEqual(computed, computed));
        assertFalse(OfflineBundleDiff.digestsEqual(computed, "invalid"));
    }

    @Test
    public void manifestFormatSortsDeterministicallyAndRejectsInvalidEntries() {
        Map<String, String> input = new HashMap<String, String>();
        input.put("zeta-app", DIGEST_B);
        input.put("alpha-app", DIGEST_A);
        String tsv = OfflineBundleDiff.formatManifest(input);
        assertEquals("alpha-app\t" + DIGEST_A + "\nzeta-app\t" + DIGEST_B + "\n", tsv);
        assertEquals("", OfflineBundleDiff.formatManifest(Collections.<String, String>emptyMap()));
        assertEquals("", OfflineBundleDiff.formatManifest(null));

        Map<String, String> badId = Collections.singletonMap("../escape", DIGEST_A);
        try {
            OfflineBundleDiff.formatManifest(badId);
            fail("Expected IllegalArgumentException for invalid module ID");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("Invalid offline module ID"));
        }

        Map<String, String> badDigest = Collections.singletonMap("alpha-app", "SHORT");
        try {
            OfflineBundleDiff.formatManifest(badDigest);
            fail("Expected IllegalArgumentException for invalid digest");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("Invalid SHA-256 digest"));
        }
    }

    @Test
    public void parseManifestIgnoresMalformedLinesAndPoisonsConflictingDuplicates() {
        String raw = ""
                + "alpha\t" + DIGEST_A + "\r\n"
                + "alpha\t" + DIGEST_A + "\n"
                + "conflict\t" + DIGEST_A + "\n"
                + "conflict\t" + DIGEST_B + "\n"
                + "conflict\t" + DIGEST_A + "\n"
                + "malformed-no-tab\n"
                + "extra\ttab\t" + DIGEST_C + "\n"
                + "INVALID_ID\t" + DIGEST_C + "\n"
                + "beta\t" + DIGEST_C + "\n";

        Map<String, String> parsed = OfflineBundleDiff.parseManifest(raw);
        assertEquals(2, parsed.size());
        assertEquals(DIGEST_A, parsed.get("alpha"));
        assertEquals(DIGEST_C, parsed.get("beta"));
        assertFalse(parsed.containsKey("conflict"));
        assertTrue(OfflineBundleDiff.parseManifest(null).isEmpty());
        assertTrue(OfflineBundleDiff.parseManifest("").isEmpty());
    }

    @Test
    public void differentialPlanPartitionsStatesAndFormatsSummary() {
        Map<String, String> installed = new HashMap<String, String>();
        installed.put("keep-me", DIGEST_A);
        installed.put("stale-me", DIGEST_B);
        installed.put("drop-me", DIGEST_C);
        installed.put("corrupt-local", "not-valid-hex");

        Map<String, String> remote = new HashMap<String, String>();
        remote.put("keep-me", DIGEST_A);
        remote.put("stale-me", DIGEST_D);
        remote.put("new-app", DIGEST_C);
        remote.put("corrupt-local", DIGEST_D);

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

        assertEquals(OfflineBundleDiff.ModuleState.UNCHANGED, plan.stateOf("keep-me"));
        assertEquals(OfflineBundleDiff.ModuleState.STALE, plan.stateOf("stale-me"));
        assertEquals(OfflineBundleDiff.ModuleState.MISSING, plan.stateOf("new-app"));
        assertEquals(OfflineBundleDiff.ModuleState.MISSING, plan.stateOf("corrupt-local"));
        assertEquals(OfflineBundleDiff.ModuleState.REMOVED, plan.stateOf("drop-me"));
        assertNull(plan.stateOf("unknown"));
        assertNull(plan.stateOf(null));

        assertEquals(
                new HashSet<String>(Arrays.asList("corrupt-local", "new-app")),
                plan.missing());
        assertEquals("download 3 (2 new, 1 stale), remove 1, keep 1", plan.formatSummary());

        OfflineBundleDiff.RefreshPlan empty = OfflineBundleDiff.emptyPlan();
        assertTrue(empty.isUpToDate());
        assertFalse(empty.hasChanges());
        assertEquals("up to date (0 modules)", empty.formatSummary());

        OfflineBundleDiff.RefreshPlan single = OfflineBundleDiff.plan(
                Collections.singletonMap("solo", DIGEST_A),
                Collections.singletonMap("solo", DIGEST_A));
        assertTrue(single.isUpToDate());
        assertEquals("up to date (1 module)", single.formatSummary());
    }

    @Test
    public void applyOutcomesAndMergeManifestFailClosedOnErrorsAndInvalidUpdates() {
        Map<String, String> current = new HashMap<String, String>();
        current.put("keep", DIGEST_A);
        current.put("remove-via-set", DIGEST_B);
        current.put("remove-via-outcome", DIGEST_C);
        current.put("bad-local", "xyz");

        OfflineBundleDiff.RefreshOutcome updated = new OfflineBundleDiff.RefreshOutcome(
                "added", OfflineBundleDiff.ModuleState.UNCHANGED, DIGEST_D, DIGEST_D, null);
        OfflineBundleDiff.RefreshOutcome errored = new OfflineBundleDiff.RefreshOutcome(
                "keep", OfflineBundleDiff.ModuleState.STALE, DIGEST_A, DIGEST_D, "network timeout");
        OfflineBundleDiff.RefreshOutcome removed = new OfflineBundleDiff.RefreshOutcome(
                "remove-via-outcome", OfflineBundleDiff.ModuleState.REMOVED, null, null, null);

        assertTrue(updated.isUpToDate());
        assertTrue(updated.hasRetainedModule());
        assertFalse(updated.hasError());
        assertTrue(errored.hasError());
        assertFalse(errored.isUpToDate());
        assertTrue(errored.hasRetainedModule());

        Set<String> removedIds = Collections.singleton("remove-via-set");
        Map<String, String> next = OfflineBundleDiff.applyOutcomes(
                current, Arrays.asList(updated, errored, removed), removedIds);
        assertEquals(2, next.size());
        assertEquals(DIGEST_A, next.get("keep"));
        assertEquals(DIGEST_D, next.get("added"));

        Map<String, String> merged = OfflineBundleDiff.mergeManifest(
                current,
                Collections.singletonMap("fresh", DIGEST_D),
                Collections.singleton("remove-via-set"));
        assertEquals(3, merged.size());
        assertEquals(DIGEST_A, merged.get("keep"));
        assertEquals(DIGEST_C, merged.get("remove-via-outcome"));
        assertEquals(DIGEST_D, merged.get("fresh"));
        assertFalse(merged.containsKey("bad-local"));

        try {
            OfflineBundleDiff.mergeManifest(current, Collections.singletonMap("bad", "invalid"), null);
            fail("Expected IllegalArgumentException for invalid update digest");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("Invalid SHA-256 digest"));
        }
    }
}
