package today.developing.id.launchpad;

import org.junit.Test;

import java.nio.charset.StandardCharsets;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.Map;

import static org.junit.Assert.*;

/**
 * Edge-case unit tests for {@link OfflineBundleDiff} SHA-256 validation,
 * TSV manifest round-tripping/poisoning, and differential refresh planning (Lane B 1934z).
 */
public final class OfflineBundleDiff1934zTest {

    private static final String EMPTY_SHA256 =
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    private static final String HELLO_SHA256 =
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
    private static final String ALT_SHA256 =
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    @Test
    public void digestValidationAndHashingInvariants() {
        assertEquals("digests.tsv", OfflineBundleDiff.MANIFEST_FILE);
        assertTrue(OfflineBundleDiff.isValidDigest(EMPTY_SHA256));
        assertFalse(OfflineBundleDiff.isValidDigest(null));
        assertFalse(OfflineBundleDiff.isValidDigest(""));
        assertFalse(OfflineBundleDiff.isValidDigest(EMPTY_SHA256.toUpperCase()));
        assertFalse(OfflineBundleDiff.isValidDigest(EMPTY_SHA256.substring(0, 63)));
        assertFalse(OfflineBundleDiff.isValidDigest(EMPTY_SHA256 + "0"));

        assertEquals(EMPTY_SHA256, OfflineBundleDiff.sha256Hex(new byte[0]));
        assertEquals(HELLO_SHA256, OfflineBundleDiff.sha256Hex("hello".getBytes(StandardCharsets.UTF_8)));
        assertEquals("000aff", OfflineBundleDiff.hex(new byte[]{0x00, 0x0a, (byte) 0xff}));

        assertTrue(OfflineBundleDiff.digestsEqual(HELLO_SHA256, HELLO_SHA256));
        assertFalse(OfflineBundleDiff.digestsEqual(HELLO_SHA256, EMPTY_SHA256));
        assertFalse(OfflineBundleDiff.digestsEqual(HELLO_SHA256, "invalid"));
        assertTrue(OfflineBundleDiff.matchesDigest("hello".getBytes(StandardCharsets.UTF_8), HELLO_SHA256));
        assertFalse(OfflineBundleDiff.matchesDigest(null, HELLO_SHA256));
        assertFalse(OfflineBundleDiff.matchesDigest("hello".getBytes(StandardCharsets.UTF_8), "not-a-digest"));
    }

    @Test
    public void formatManifestSortsDeterministicallyAndFailsClosedOnInvalidEntries() {
        assertEquals("", OfflineBundleDiff.formatManifest(null));
        assertEquals("", OfflineBundleDiff.formatManifest(Collections.<String, String>emptyMap()));

        Map<String, String> unsorted = new LinkedHashMap<String, String>();
        unsorted.put("zeta", ALT_SHA256);
        unsorted.put("alpha", HELLO_SHA256);
        String formatted = OfflineBundleDiff.formatManifest(unsorted);
        assertEquals("alpha\t" + HELLO_SHA256 + "\nzeta\t" + ALT_SHA256 + "\n", formatted);
        assertEquals(unsorted, OfflineBundleDiff.parseManifest(formatted));

        try {
            OfflineBundleDiff.formatManifest(Collections.singletonMap("../escape", HELLO_SHA256));
            fail("Expected IllegalArgumentException for invalid module ID");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("Invalid offline module ID"));
        }

        try {
            OfflineBundleDiff.formatManifest(Collections.singletonMap("alpha", "bad-digest"));
            fail("Expected IllegalArgumentException for invalid SHA-256 digest");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("Invalid SHA-256 digest"));
        }
    }

    @Test
    public void parseManifestIgnoresMalformedLinesAndPoisonsConflictingDuplicates() {
        assertTrue(OfflineBundleDiff.parseManifest(null).isEmpty());
        assertTrue(OfflineBundleDiff.parseManifest("").isEmpty());

        String manifest = ""
                + "\r\n"
                + "no-tab-line\r\n"
                + "too\tmany\ttabs\n"
                + "../bad-id\t" + HELLO_SHA256 + "\n"
                + "bad-digest\t1234\n"
                + "same\t" + HELLO_SHA256 + "\r\n"
                + "same\t" + HELLO_SHA256 + "\n"
                + "conflict\t" + HELLO_SHA256 + "\n"
                + "conflict\t" + ALT_SHA256 + "\n"
                + "conflict\t" + HELLO_SHA256 + "\n"
                + "clean\t" + EMPTY_SHA256; // no trailing newline

        Map<String, String> parsed = OfflineBundleDiff.parseManifest(manifest);
        assertEquals(2, parsed.size());
        assertEquals(HELLO_SHA256, parsed.get("same"));
        assertEquals(EMPTY_SHA256, parsed.get("clean"));
        assertFalse("Conflicting duplicate ID must remain poisoned", parsed.containsKey("conflict"));
    }

    @Test
    public void planPartitionsModulesAndRefreshOutcomeValueSemantics() {
        Map<String, String> installed = new LinkedHashMap<String, String>();
        installed.put("keep", HELLO_SHA256);
        installed.put("stale", EMPTY_SHA256);
        installed.put("old", ALT_SHA256);
        installed.put("corrupt", "not-valid-hex"); // ignored on local side

        Map<String, String> remote = new LinkedHashMap<String, String>();
        remote.put("keep", HELLO_SHA256);
        remote.put("stale", ALT_SHA256);
        remote.put("fresh", EMPTY_SHA256);
        remote.put("corrupt", HELLO_SHA256);

        OfflineBundleDiff.RefreshPlan plan = OfflineBundleDiff.plan(installed, remote);
        assertTrue(plan.hasDownloads());
        assertTrue(plan.hasChanges());
        assertFalse(plan.isUpToDate());
        assertEquals(3, plan.downloadCount());
        assertEquals(4, plan.totalRemoteCount());

        assertEquals(OfflineBundleDiff.ModuleState.UNCHANGED, plan.stateOf("keep"));
        assertEquals(OfflineBundleDiff.ModuleState.STALE, plan.stateOf("stale"));
        assertEquals(OfflineBundleDiff.ModuleState.MISSING, plan.stateOf("fresh"));
        assertEquals(OfflineBundleDiff.ModuleState.MISSING, plan.stateOf("corrupt"));
        assertEquals(OfflineBundleDiff.ModuleState.REMOVED, plan.stateOf("old"));
        assertNull(plan.stateOf("unknown"));
        assertNull(plan.stateOf(null));

        OfflineBundleDiff.RefreshPlan emptyPlan = OfflineBundleDiff.plan(null, null);
        assertTrue(emptyPlan.isUpToDate());
        assertFalse(emptyPlan.hasDownloads());
        assertFalse(emptyPlan.hasChanges());
        assertEquals(0, emptyPlan.totalRemoteCount());
        assertEquals(plan, OfflineBundleDiff.plan(installed, remote));
        assertEquals(plan.hashCode(), OfflineBundleDiff.plan(installed, remote).hashCode());
        assertTrue(plan.toString().contains("stale"));

        OfflineBundleDiff.RefreshOutcome ok = new OfflineBundleDiff.RefreshOutcome(
                "keep", OfflineBundleDiff.ModuleState.UNCHANGED, HELLO_SHA256, HELLO_SHA256, null);
        OfflineBundleDiff.RefreshOutcome err = new OfflineBundleDiff.RefreshOutcome(
                "stale", OfflineBundleDiff.ModuleState.STALE, EMPTY_SHA256, ALT_SHA256, "timeout");
        assertTrue(ok.isUpToDate());
        assertFalse(ok.hasError());
        assertFalse(err.isUpToDate());
        assertTrue(err.hasError());
        assertNotEquals(ok, err);
        assertTrue(err.toString().contains("error=timeout"));

        try {
            OfflineBundleDiff.plan(installed, Collections.singletonMap("bad", "short"));
            fail("Expected IllegalArgumentException for invalid remote digest");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("Invalid remote SHA-256 digest"));
        }
    }
}
