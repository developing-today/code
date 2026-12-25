package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

public class UpdateReleaseEdgeTest {

    private static final String VALID_HASH =
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    private static final String VALID_COMMIT = "0123456789abcdef0123456789abcdef01234567";
    private static final String VALID_JSON = "{"
            + "\"schema\":1,"
            + "\"package\":\"today.developing.id.launchpad\","
            + "\"versionCode\":42,"
            + "\"versionName\":\"1.2.3\","
            + "\"size\":1048576,"
            + "\"sha256\":\"" + VALID_HASH + "\","
            + "\"commit\":\"" + VALID_COMMIT + "\""
            + "}";

    @Test
    public void parseOrNullReturnsNullOnMalformedOrWrongPackage() {
        assertNull(UpdateRelease.parseOrNull(null));
        assertNull(UpdateRelease.parseOrNull("{"));
        assertNull(UpdateRelease.parseOrNull("{\"schema\":1,\"package\":\"other.pkg\"}"));

        UpdateRelease parsed = UpdateRelease.parseOrNull(VALID_JSON);
        assertNotNull(parsed);
        assertEquals("1.2.3", parsed.version);
    }

    @Test
    public void isTrustedUrlRejectsNullEmptyMalformedAndUntrustedHosts() {
        assertFalse(UpdateRelease.isTrustedUrl(null));
        assertFalse(UpdateRelease.isTrustedUrl(""));
        assertFalse(UpdateRelease.isTrustedUrl("not a url"));
        assertFalse(UpdateRelease.isTrustedUrl("http://github.com/developing-today/code/releases/download/a/b.apk"));
        assertFalse(UpdateRelease.isTrustedUrl("https://evil.example.com/ID-Launchpad-1.2.3.apk"));
        assertTrue(UpdateRelease.isTrustedUrl(
                "https://github.com/developing-today/code/releases/download/id-launchpad-v1.2.3/ID-Launchpad-1.2.3.apk"));
        assertTrue(UpdateRelease.isTrustedUrl(
                "https://objects.githubusercontent.com/github-production-release-asset/12345"));
    }

    @Test
    public void matchesHashTrimsAndIgnoresCase() {
        UpdateRelease release = UpdateRelease.parseOrNull(VALID_JSON);
        assertNotNull(release);
        assertFalse(release.matchesHash(null));
        assertFalse(release.matchesHash(""));
        assertFalse(release.matchesHash("deadbeef"));
        assertTrue(release.matchesHash(VALID_HASH));
        assertTrue(release.matchesHash("  " + VALID_HASH.toUpperCase() + "\n"));
    }

    @Test
    public void remainingCooldownMsHandlesSuccessFailureAndClockSkew() {
        long t0 = 1_000_000L;
        long oneHour = 60 * 60_000L;
        long oneDay = 24 * oneHour;

        assertEquals(0L, UpdateRelease.remainingCooldownMs(t0, 0L, 0L));
        assertEquals(0L, UpdateRelease.remainingCooldownMs(t0 - 1, t0, t0));
        assertEquals(oneDay - 5000L, UpdateRelease.remainingCooldownMs(t0 + 5000L, t0, t0));
        assertEquals(0L, UpdateRelease.remainingCooldownMs(t0 + oneDay, t0, t0));
        assertEquals(oneHour - 10_000L, UpdateRelease.remainingCooldownMs(t0 + 10_000L, t0, t0 - 1));
        assertEquals(0L, UpdateRelease.remainingCooldownMs(t0 + oneHour + 1, t0, t0 - 1));
    }
}
