package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Set;
import org.junit.Test;

/** Unit tests for {@link OfflineBundleDiff} digest validation, planning, and manifest merging. */
public final class OfflineBundleDiff1738zTest {

    private static final String DIGEST_A =
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    private static final String DIGEST_B =
            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    private static final String DIGEST_C =
            "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

    @Test
    public void sha256DigestValidationNormalizationAndMatching() {
        byte[] payload = "offline-wasm-module".getBytes(StandardCharsets.UTF_8);
        String computed = OfflineBundleDiff.sha256Hex(payload);
        assertEquals(64, computed.length());
        assertTrue(OfflineBundleDiff.isValidDigest(computed));
        assertTrue(OfflineBundleDiff.matchesDigest(payload, computed));
        assertFalse(OfflineBundleDiff.matchesDigest(payload, DIGEST_A));
        assertFalse(OfflineBundleDiff.matchesDigest(null, computed));
        assertFalse(OfflineBundleDiff.matchesDigest(payload, "not-a-digest"));

        String paddedUpper = "  " + computed.toUpperCase(java.util.Locale.ROOT) + "\n";
        assertEquals(computed, OfflineBundleDiff.normalizeDigest(paddedUpper));
        assertNull(OfflineBundleDiff.normalizeDigest(null));
        assertNull(OfflineBundleDiff.normalizeDigest("abc"));
        assertNull(OfflineBundleDiff.normalizeDigest(computed.substring(0, 63) + "z"));

        assertTrue(OfflineBundleDiff.digestsEqual(computed, computed));
        assertFalse(OfflineBundleDiff.digestsEqual(computed, DIGEST_B));
        assertFalse(OfflineBundleDiff.digestsEqual(computed, null));

        try {
            OfflineBundleDiff.hex(null);
            fail("Expected IllegalArgumentException for null digest bytes");
        } catch (IllegalArgumentException expected) {
            assertNotNull(expected.getMessage());
        }

        try {
            OfflineBundleDiff.sha256Hex(null);
            fail("Expected IllegalArgumentException for null module bytes");
        } catch (IllegalArgumentException expected) {
            assertNotNull(expected.getMessage());
        }
    }

    @Test
    public void formatAndParseManifestDeterministicSortingAndPoisoning() {
        assertEquals("", OfflineBundleDiff.formatManifest(null));
        assertEquals("", OfflineBundleDiff.formatManifest(Collections.<String, String>emptyMap()));

        Map<String, String> unsorted = new LinkedHashMap<String, String>();
        unsorted.put("zebra", DIGEST_C);
        unsorted.put("alpha", DIGEST_A);
        unsorted.put("middle", DIGEST_B);

        String formatted = OfflineBundleDiff.formatManifest(unsorted);
        String expectedTsv =
                "alpha\t" + DIGEST_A + "\n"
                        + "middle\t" + DIGEST_B + "\n"
                        + "zebra\t" + DIGEST_C + "\n";
        assertEquals(expectedTsv, formatted);
        assertEquals(unsorted, OfflineBundleDiff.parseManifest(formatted));

        String messy =
                "\r\n"
                        + "alpha\t" + DIGEST_A + "\r\n"
                        + "alpha\t" + DIGEST_A + "\n"
                        + "conflict\t" + DIGEST_A + "\n"
                        + "conflict\t" + DIGEST_B + "\n"
                        + "conflict\t" + DIGEST_A + "\n"
                        + "bad_extra\t" + DIGEST_A + "\textra\n"
                        + "bad_digest\tshort\n"
                        + "../escape\t" + DIGEST_C + "\n"
                        + "no_tab_line\n"
                        + "beta\t" + DIGEST_B;
        Map<String, String> parsed = OfflineBundleDiff.parseManifest(messy);
        assertEquals(2, parsed.size());
        assertEquals(DIGEST_A, parsed.get("alpha"));
        assertEquals(DIGEST_B, parsed.get("beta"));
        assertFalse(parsed.containsKey("conflict"));

        Map<String, String> badId = new HashMap<String, String>();
        badId.put("../bad", DIGEST_A);
        try {
            OfflineBundleDiff.formatManifest(badId);
            fail("Expected IllegalArgumentException for invalid module ID");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("Invalid offline module ID"));
        }

        Map<String, String> badDigest = new HashMap<String, String>();
        badDigest.put("alpha", "1234");
        try {
            OfflineBundleDiff.formatManifest(badDigest);
            fail("Expected IllegalArgumentException for invalid digest");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("Invalid SHA-256 digest"));
        }
    }

    @Test
    public void planDifferentialRefreshPartitionsAndSummary() {
        OfflineBundleDiff.RefreshPlan empty = OfflineBundleDiff.emptyPlan();
        assertTrue(empty.isUpToDate());
        assertFalse(empty.hasDownloads());
        assertFalse(empty.hasChanges());
        assertEquals("up to date (0 modules)", empty.formatSummary());
        assertNull(empty.stateOf("alpha"));
        assertNull(empty.stateOf(null));

        Map<String, String> installed = new HashMap<String, String>();
        installed.put("keep", DIGEST_A);
        installed.put("stale", DIGEST_A);
        installed.put("removed", DIGEST_C);
        installed.put("corrupt", "not-hex");

        Map<String, String> remote = new HashMap<String, String>();
        remote.put("keep", DIGEST_A);
        remote.put("stale", DIGEST_B);
        remote.put("fresh", DIGEST_C);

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
        assertEquals(OfflineBundleDiff.ModuleState.REMOVED, plan.stateOf("removed"));
        assertNull(plan.stateOf("corrupt"));
        assertEquals(
                "download 2 (1 new, 1 stale), remove 1, keep 1",
                plan.formatSummary());

        Map<String, String> single = Collections.singletonMap("solo", DIGEST_A);
        OfflineBundleDiff.RefreshPlan upToDate = OfflineBundleDiff.plan(single, single);
        assertTrue(upToDate.isUpToDate());
        assertEquals("up to date (1 module)", upToDate.formatSummary());

        Map<String, String> invalidRemote = Collections.singletonMap("solo", "bad");
        try {
            OfflineBundleDiff.plan(single, invalidRemote);
            fail("Expected IllegalArgumentException for invalid remote digest");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("Invalid remote SHA-256 digest"));
        }
    }

    @Test
    public void applyOutcomesAndMergeManifestFailClosed() {
        Map<String, String> current = new HashMap<String, String>();
        current.put("keep", DIGEST_A);
        current.put("drop-by-set", DIGEST_B);
        current.put("drop-by-outcome", DIGEST_C);
        current.put("corrupt", "bad");

        OfflineBundleDiff.RefreshOutcome updated =
                new OfflineBundleDiff.RefreshOutcome(
                        "added",
                        OfflineBundleDiff.ModuleState.UNCHANGED,
                        DIGEST_B,
                        DIGEST_B,
                        null);
        OfflineBundleDiff.RefreshOutcome failed =
                new OfflineBundleDiff.RefreshOutcome(
                        "keep",
                        OfflineBundleDiff.ModuleState.STALE,
                        DIGEST_A,
                        DIGEST_C,
                        "network timeout");
        OfflineBundleDiff.RefreshOutcome removedOutcome =
                new OfflineBundleDiff.RefreshOutcome(
                        "drop-by-outcome",
                        OfflineBundleDiff.ModuleState.REMOVED,
                        null,
                        null,
                        null);

        assertTrue(updated.isUpToDate());
        assertFalse(updated.hasError());
        assertTrue(updated.hasRetainedModule());
        assertFalse(failed.isUpToDate());
        assertTrue(failed.hasError());
        assertTrue(failed.hasRetainedModule());
        assertFalse(removedOutcome.hasRetainedModule());

        Map<String, String> next =
                OfflineBundleDiff.applyOutcomes(
                        current,
                        Arrays.asList(updated, failed, removedOutcome, null),
                        Collections.singleton("drop-by-set"));
        assertEquals(2, next.size());
        assertEquals(DIGEST_A, next.get("keep"));
        assertEquals(DIGEST_B, next.get("added"));
        assertFalse(next.containsKey("corrupt"));

        Map<String, String> updates = Collections.singletonMap("fresh", DIGEST_C);
        Set<String> removals = new HashSet<String>(Collections.singletonList("keep"));
        Map<String, String> merged = OfflineBundleDiff.mergeManifest(next, updates, removals);
        assertEquals(2, merged.size());
        assertEquals(DIGEST_B, merged.get("added"));
        assertEquals(DIGEST_C, merged.get("fresh"));
        assertFalse(merged.containsKey("keep"));

        Map<String, String> badUpdate = Collections.singletonMap("fresh", "not-valid");
        try {
            OfflineBundleDiff.mergeManifest(next, badUpdate, null);
            fail("Expected IllegalArgumentException for invalid manifest update digest");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("Invalid SHA-256 digest"));
        }
    }
}
