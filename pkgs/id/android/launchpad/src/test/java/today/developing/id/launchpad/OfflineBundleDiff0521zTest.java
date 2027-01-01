package today.developing.id.launchpad;

import java.nio.charset.StandardCharsets;
import java.util.Collections;
import java.util.HashMap;
import java.util.Map;
import org.junit.Test;

import static org.junit.Assert.*;

/**
 * Pure-JDK JUnit 4 invariants for {@link OfflineBundleDiff} digest validation,
 * TSV manifest roundtrip/poisoning, differential {@link OfflineBundleDiff.RefreshPlan},
 * and {@link OfflineBundleDiff.RefreshOutcome} (Refs #25996, Refs #29615).
 */
public class OfflineBundleDiff0521zTest {

    private static String repeatHex(char hexDigit) {
        StringBuilder sb = new StringBuilder(64);
        for (int i = 0; i < 64; i++) {
            sb.append(hexDigit);
        }
        return sb.toString();
    }

    @Test
    public void digestValidationNormalizationAndSha256Matching() {
        String d1 = OfflineBundleDiff.sha256Hex("hello-wasm".getBytes(StandardCharsets.UTF_8));
        assertTrue(OfflineBundleDiff.isValidDigest(d1));
        assertTrue(OfflineBundleDiff.matchesDigest("hello-wasm".getBytes(StandardCharsets.UTF_8), d1));
        assertFalse(OfflineBundleDiff.matchesDigest("other".getBytes(StandardCharsets.UTF_8), d1));
        assertFalse(OfflineBundleDiff.matchesDigest(null, d1));

        assertEquals(d1, OfflineBundleDiff.normalizeDigest("  " + d1.toUpperCase(java.util.Locale.ROOT) + " \n"));
        assertNull(OfflineBundleDiff.normalizeDigest("not-a-digest"));
        assertNull(OfflineBundleDiff.normalizeDigest(null));

        assertFalse(OfflineBundleDiff.isValidDigest(null));
        assertFalse(OfflineBundleDiff.isValidDigest(""));
        assertFalse(OfflineBundleDiff.isValidDigest(d1.toUpperCase(java.util.Locale.ROOT)));
        assertTrue(OfflineBundleDiff.digestsEqual(d1, d1));
        assertFalse(OfflineBundleDiff.digestsEqual(d1, repeatHex('0')));
        assertFalse(OfflineBundleDiff.digestsEqual("bad", "bad"));
    }

    @Test
    public void manifestFormatAndParseFailClosedOnConflictingDuplicatesAndMalformedLines() {
        String da = repeatHex('a');
        String db = repeatHex('b');
        String dc = repeatHex('c');

        Map<String, String> input = new HashMap<String, String>();
        input.put("zeta", db);
        input.put("alpha", da);

        String formatted = OfflineBundleDiff.formatManifest(input);
        assertEquals("alpha\t" + da + "\nzeta\t" + db + "\n", formatted);

        Map<String, String> parsed = OfflineBundleDiff.parseManifest(formatted);
        assertEquals(2, parsed.size());
        assertEquals(da, parsed.get("alpha"));
        assertEquals(db, parsed.get("zeta"));

        // Conflicting duplicate IDs must be poisoned and omitted; identical duplicates stay.
        String tricky = ""
                + "alpha\t" + da + "\r\n"
                + "alpha\t" + da + "\n"
                + "beta\t" + db + "\n"
                + "beta\t" + dc + "\n"
                + "bad line without tab\n"
                + "extra\t" + da + "\ttrailing\n"
                + "../escape\t" + da + "\n";
        Map<String, String> safe = OfflineBundleDiff.parseManifest(tricky);
        assertEquals(1, safe.size());
        assertEquals(da, safe.get("alpha"));
        assertFalse(safe.containsKey("beta"));
    }

    @Test
    public void refreshPlanPartitionsUnchangedStaleMissingAndRemovedDeterministically() {
        String d1 = repeatHex('1');
        String d2 = repeatHex('2');
        String d3 = repeatHex('3');
        String d4 = repeatHex('4');

        Map<String, String> installed = new HashMap<String, String>();
        installed.put("keep", d1);
        installed.put("stale", d2);
        installed.put("drop", d3);
        installed.put("corrupt", "not-valid-hex");

        Map<String, String> remote = new HashMap<String, String>();
        remote.put("keep", d1);
        remote.put("stale", d4);
        remote.put("fresh", d3);
        remote.put("corrupt", d2);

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

        assertEquals(OfflineBundleDiff.ModuleState.UNCHANGED, plan.stateOf("keep"));
        assertEquals(OfflineBundleDiff.ModuleState.STALE, plan.stateOf("stale"));
        assertEquals(OfflineBundleDiff.ModuleState.MISSING, plan.stateOf("fresh"));
        assertEquals(OfflineBundleDiff.ModuleState.MISSING, plan.stateOf("corrupt"));
        assertEquals(OfflineBundleDiff.ModuleState.REMOVED, plan.stateOf("drop"));
        assertNull(plan.stateOf("unknown"));
        assertNull(plan.stateOf(null));

        assertTrue(plan.missing().contains("fresh"));
        assertTrue(plan.missing().contains("corrupt"));
        assertFalse(plan.missing().contains("stale"));
        assertEquals("download 3 (2 new, 1 stale), remove 1, keep 1", plan.formatSummary());

        OfflineBundleDiff.RefreshPlan upToDate = OfflineBundleDiff.plan(
                Collections.singletonMap("solo", d1),
                Collections.singletonMap("solo", d1));
        assertTrue(upToDate.isUpToDate());
        assertEquals("up to date (1 module)", upToDate.formatSummary());

        OfflineBundleDiff.RefreshOutcome okOutcome = new OfflineBundleDiff.RefreshOutcome(
                "solo", OfflineBundleDiff.ModuleState.UNCHANGED, d1, d1, null);
        assertTrue(okOutcome.isUpToDate());
        assertFalse(okOutcome.hasError());
        assertTrue(okOutcome.hasRetainedModule());

        OfflineBundleDiff.RefreshOutcome errOutcome = new OfflineBundleDiff.RefreshOutcome(
                "stale", OfflineBundleDiff.ModuleState.STALE, d2, d4, "network timeout");
        assertFalse(errOutcome.isUpToDate());
        assertTrue(errOutcome.hasError());
        assertTrue(errOutcome.hasRetainedModule());
    }
}
