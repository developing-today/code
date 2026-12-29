package today.developing.id.launchpad;

import org.junit.Test;

import java.nio.charset.StandardCharsets;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;

import static org.junit.Assert.*;

/** Unit tests for OfflineBundleDiff manifest parsing, differential planning, and merge invariants. */
public final class OfflineBundleDiff0730zTest {
    private static String hexOf(String seed) {
        return OfflineBundleDiff.sha256Hex(seed.getBytes(StandardCharsets.UTF_8));
    }

    @Test public void parseManifestDropsConflictingDuplicateIdsAndIgnoresMalformedLines() {
        String digestA = hexOf("alpha-v1");
        String digestB1 = hexOf("beta-v1");
        String digestB2 = hexOf("beta-v2");
        String digestC = hexOf("gamma-v1");

        String raw = ""
                + "alpha\t" + digestA + "\n"
                + "beta\t" + digestB1 + "\r\n"
                + "beta\t" + digestB2 + "\n"
                + "bad line without tab\n"
                + "extra\t" + digestA + "\tcolumn\n"
                + "../traversal\t" + digestA + "\n"
                + "gamma\tnot-a-sha256\n"
                + "gamma\t" + digestC + "\n";

        Map<String, String> parsed = OfflineBundleDiff.parseManifest(raw);
        assertEquals(2, parsed.size());
        assertEquals(digestA, parsed.get("alpha"));
        assertEquals(digestC, parsed.get("gamma"));
        assertFalse("Conflicting duplicate ID must fail closed", parsed.containsKey("beta"));
    }

    @Test public void formatManifestIsDeterministicAndFailsClosedOnInvalidEntries() {
        String digestA = hexOf("a");
        String digestZ = hexOf("z");
        Map<String, String> unsorted = new HashMap<String, String>();
        unsorted.put("zebra", digestZ);
        unsorted.put("alpha", digestA);

        String formatted = OfflineBundleDiff.formatManifest(unsorted);
        assertEquals("alpha\t" + digestA + "\nzebra\t" + digestZ + "\n", formatted);
        assertEquals(unsorted, OfflineBundleDiff.parseManifest(formatted));

        Map<String, String> badDigest = Collections.singletonMap("alpha", "SHORT");
        try {
            OfflineBundleDiff.formatManifest(badDigest);
            fail("Expected IllegalArgumentException for invalid digest");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("alpha"));
        }
    }

    @Test public void planPartitionsMissingStaleUnchangedAndRemovedDeterministically() {
        String d1 = hexOf("v1");
        String d2 = hexOf("v2");
        String d3 = hexOf("v3");

        Map<String, String> installed = new HashMap<String, String>();
        installed.put("keep", d1);
        installed.put("stale-app", d1);
        installed.put("old-app", d1);
        installed.put("corrupt-local", "not-valid-hex");

        Map<String, String> remote = new HashMap<String, String>();
        remote.put("keep", d1);
        remote.put("stale-app", d2);
        remote.put("brand-new", d3);
        remote.put("corrupt-local", d3);

        OfflineBundleDiff.RefreshPlan plan = OfflineBundleDiff.plan(installed, remote);
        assertTrue(plan.hasDownloads());
        assertTrue(plan.hasChanges());
        assertFalse(plan.isUpToDate());
        assertEquals(3, plan.downloadCount());
        assertEquals(1, plan.staleCount());
        assertEquals(2, plan.missingCount());
        assertEquals(1, plan.removedCount());
        assertEquals(1, plan.unchangedCount());
        assertEquals(4, plan.totalRemoteCount());

        assertTrue(plan.unchanged.contains("keep"));
        assertTrue(plan.stale.contains("stale-app"));
        assertTrue(plan.missing().contains("brand-new"));
        assertTrue(plan.missing().contains("corrupt-local"));
        assertTrue(plan.removed.contains("old-app"));
        assertEquals("download 3 (2 new, 1 stale), remove 1, keep 1", plan.formatSummary());
    }

    @Test public void mergeManifestDropsInvalidBaseAndAppliesUpdatesAfterRemovals() {
        String d1 = hexOf("one");
        String d2 = hexOf("two");

        Map<String, String> base = new HashMap<String, String>();
        base.put("keep", d1);
        base.put("drop-me", d1);
        base.put("bad-base", "xyz");

        Set<String> removals = new HashSet<String>();
        removals.add("drop-me");

        Map<String, String> updates = new HashMap<String, String>();
        updates.put("added", d2);

        Map<String, String> merged = OfflineBundleDiff.mergeManifest(base, updates, removals);
        assertEquals(2, merged.size());
        assertEquals(d1, merged.get("keep"));
        assertEquals(d2, merged.get("added"));
        assertFalse(merged.containsKey("drop-me"));
        assertFalse(merged.containsKey("bad-base"));
    }

    @Test public void digestHelpersAndEmptyPlanEnforceExactMatches() {
        byte[] payload = "roc-wasm-module".getBytes(StandardCharsets.UTF_8);
        String digest = OfflineBundleDiff.sha256Hex(payload);
        assertTrue(OfflineBundleDiff.isValidDigest(digest));
        assertTrue(OfflineBundleDiff.matchesDigest(payload, digest));
        assertFalse(OfflineBundleDiff.matchesDigest(payload, hexOf("other")));
        assertFalse(OfflineBundleDiff.matchesDigest(null, digest));

        OfflineBundleDiff.RefreshPlan empty = OfflineBundleDiff.emptyPlan();
        assertTrue(empty.isUpToDate());
        assertFalse(empty.hasChanges());
        assertEquals("up to date (0 modules)", empty.formatSummary());
    }
}
