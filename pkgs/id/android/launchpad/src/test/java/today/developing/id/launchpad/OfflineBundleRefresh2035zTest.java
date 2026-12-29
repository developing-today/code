package today.developing.id.launchpad;

import org.junit.Test;

import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeSet;

import static org.junit.Assert.*;

/**
 * Unit tests for {@link OfflineBundleRefresh} catalog JSON parser hardening,
 * digest precedence and conflict poisoning, allowlist filtering, and outcome aggregation.
 */
public final class OfflineBundleRefresh2035zTest {
    private static final String DIGEST_A =
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    private static final String DIGEST_B =
            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    private static final String DIGEST_C =
            "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

    private static Set<String> setOf(String... values) {
        return new TreeSet<String>(Arrays.asList(values));
    }

    @Test
    public void parseCatalogDigestsHandlesPrecedenceEscapesAndNestedSkippedValues() {
        String json = "[\n"
                + "  {\"id\":\"alpha-app\",\"sha256\":\"" + DIGEST_A + "\",\"wasmSha256\":\"" + DIGEST_B + "\","
                + "   \"meta\":{\"tags\":[\"game\",true,false,null,-12.5e+2],\"emptyObj\":{},\"emptyArr\":[]}},\n"
                + "  {\"id\":\"\\u0062eta-app\",\"sha256\":\"" + DIGEST_C + "\"}\n"
                + "]";
        Map<String, String> parsed = OfflineBundleRefresh.parseCatalogDigests(json);
        assertEquals(2, parsed.size());
        assertEquals(DIGEST_B, parsed.get("alpha-app"));
        assertEquals(DIGEST_C, parsed.get("beta-app"));

        try {
            parsed.put("gamma-app", DIGEST_A);
            fail("Expected unmodifiable map");
        } catch (UnsupportedOperationException expected) {
            // expected
        }
    }

    @Test
    public void parseCatalogDigestsPoisonsConflictingDuplicatesAndAllowsIdenticalRepeats() {
        String conflictingCrossEntry = "["
                + "{\"id\":\"dup-app\",\"wasmSha256\":\"" + DIGEST_A + "\"},"
                + "{\"id\":\"dup-app\",\"wasmSha256\":\"" + DIGEST_B + "\"},"
                + "{\"id\":\"dup-app\",\"wasmSha256\":\"" + DIGEST_A + "\"},"
                + "{\"id\":\"same-app\",\"sha256\":\"" + DIGEST_C + "\"},"
                + "{\"id\":\"same-app\",\"sha256\":\"" + DIGEST_C + "\"}"
                + "]";
        Map<String, String> parsed = OfflineBundleRefresh.parseCatalogDigests(conflictingCrossEntry);
        assertFalse(parsed.containsKey("dup-app"));
        assertEquals(DIGEST_C, parsed.get("same-app"));

        String conflictingWithinObject = "["
                + "{\"id\":\"in-obj\",\"wasmSha256\":\"" + DIGEST_A + "\",\"wasmSha256\":\"" + DIGEST_B + "\"},"
                + "{\"id\":\"id-conflict\",\"id\":\"other\",\"sha256\":\"" + DIGEST_A + "\"}"
                + "]";
        assertTrue(OfflineBundleRefresh.parseCatalogDigests(conflictingWithinObject).isEmpty());
    }

    @Test
    public void parseCatalogDigestsFailsClosedOnMalformedOversizedOrDeeplyNestedInput() {
        assertTrue(OfflineBundleRefresh.parseCatalogDigests(null).isEmpty());
        assertTrue(OfflineBundleRefresh.parseCatalogDigests("").isEmpty());
        assertTrue(OfflineBundleRefresh.parseCatalogDigests("[] trailing").isEmpty());
        assertTrue(OfflineBundleRefresh.parseCatalogDigests("[{\"id\":\"a\",\"n\":01}]").isEmpty());
        assertTrue(OfflineBundleRefresh.parseCatalogDigests("[{\"id\":\"a\nb\",\"sha256\":\"" + DIGEST_A + "\"}]").isEmpty());
        assertTrue(OfflineBundleRefresh.parseCatalogDigests("[{\"id\":\"a\",\"bad\":\"\\x\"}]").isEmpty());

        StringBuilder deep = new StringBuilder("[{\"id\":\"deep\",\"sha256\":\"" + DIGEST_A + "\",\"x\":");
        for (int i = 0; i <= OfflineBundleRefresh.MAX_JSON_DEPTH + 2; i++) {
            deep.append('[');
        }
        for (int i = 0; i <= OfflineBundleRefresh.MAX_JSON_DEPTH + 2; i++) {
            deep.append(']');
        }
        deep.append("}]");
        assertTrue(OfflineBundleRefresh.parseCatalogDigests(deep.toString()).isEmpty());
    }

    @Test
    public void filterInstalledDigestsIntersectsValidInstalledAndAllowlistedOnly() {
        Map<String, String> remote = new HashMap<String, String>();
        remote.put("keep-me", DIGEST_A);
        remote.put("not-installed", DIGEST_B);
        remote.put("not-allowed", DIGEST_C);
        remote.put("../escape", DIGEST_A);
        remote.put("bad-digest", "NOT-A-VALID-HEX-DIGEST");

        Map<String, String> filtered = OfflineBundleRefresh.filterInstalledDigests(
                remote,
                setOf("keep-me", "not-allowed", "../escape", "bad-digest"),
                setOf("keep-me", "not-installed", "../escape", "bad-digest"));
        assertEquals(Collections.singletonMap("keep-me", DIGEST_A), filtered);

        assertTrue(OfflineBundleRefresh.filterInstalledDigests(null, setOf("a"), setOf("a")).isEmpty());
        assertTrue(OfflineBundleRefresh.filterInstalledDigests(remote, Collections.<String>emptySet(), setOf("keep-me")).isEmpty());
        assertTrue(OfflineBundleRefresh.filterInstalledDigests(remote, setOf("keep-me"), null).isEmpty());
    }

    @Test
    public void outcomeAggregationAndNullFailClosedPlannersWork() {
        List<OfflineBundleDiff.RefreshOutcome> outcomes = Arrays.asList(
                null,
                new OfflineBundleDiff.RefreshOutcome("z-ok", OfflineBundleDiff.ModuleState.UNCHANGED, DIGEST_A, DIGEST_A, null),
                new OfflineBundleDiff.RefreshOutcome("a-stale", OfflineBundleDiff.ModuleState.STALE, DIGEST_A, DIGEST_B, "timeout"),
                new OfflineBundleDiff.RefreshOutcome("m-missing", OfflineBundleDiff.ModuleState.MISSING, null, DIGEST_C, "404")
        );

        assertTrue(OfflineBundleRefresh.hasFailures(outcomes));
        assertFalse(OfflineBundleRefresh.hasFailures(Collections.singletonList(
                new OfflineBundleDiff.RefreshOutcome("ok", OfflineBundleDiff.ModuleState.UNCHANGED, DIGEST_A, DIGEST_A, null))));
        assertFalse(OfflineBundleRefresh.hasFailures(null));

        assertEquals(1, OfflineBundleRefresh.countByState(outcomes, OfflineBundleDiff.ModuleState.UNCHANGED));
        assertEquals(1, OfflineBundleRefresh.countByState(outcomes, OfflineBundleDiff.ModuleState.STALE));
        assertEquals(1, OfflineBundleRefresh.countByState(outcomes, OfflineBundleDiff.ModuleState.MISSING));
        assertEquals(0, OfflineBundleRefresh.countByState(outcomes, null));

        assertEquals(setOf("a-stale"), OfflineBundleRefresh.idsByState(outcomes, OfflineBundleDiff.ModuleState.STALE));
        assertTrue(OfflineBundleRefresh.idsByState(outcomes, OfflineBundleDiff.ModuleState.REMOVED).isEmpty());

        OfflineBundleDiff.RefreshPlan emptyPlan = OfflineBundleRefresh.planInstalledRefresh(
                null, Collections.singletonMap("keep-me", DIGEST_A), setOf("keep-me"));
        assertTrue(emptyPlan.isUpToDate());
        assertTrue(OfflineBundleRefresh.refreshInstalled(null, null, null, null).isEmpty());
    }
}
