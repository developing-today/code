package today.developing.id.launchpad;

import org.junit.Test;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

/** Pure JVM host unit tests for {@link UpdateRelease} parsing, trust, cooldown, and stream verification (Refs #5199). */
public final class UpdateRelease0442zTest {

    private static final String COMMIT = "0123456789abcdef0123456789abcdef01234567";

    private static String channelJson(int code, String version, int size, String sha256) {
        return "{"
                + "\"schema\":1,"
                + "\"package\":\"" + UpdateRelease.PACKAGE + "\","
                + "\"versionCode\":" + code + ","
                + "\"versionName\":\"" + version + "\","
                + "\"size\":" + size + ","
                + "\"sha256\":\"" + sha256 + "\","
                + "\"commit\":\"" + COMMIT + "\""
                + "}";
    }

    @Test
    public void parseOrNullValidatesFieldsDerivedMetadataAndAcceptsContract() throws Exception {
        byte[] payload = "launchpad-apk-bytes-0442z".getBytes(StandardCharsets.UTF_8);
        String sha = UpdateRelease.hex(UpdateRelease.sha256().digest(payload));
        UpdateRelease release = UpdateRelease.parse(channelJson(42, "1.2.3", payload.length, sha));

        assertEquals(42, release.code);
        assertEquals(payload.length, release.size);
        assertEquals("1.2.3", release.version);
        assertEquals("id-launchpad-v1.2.3", release.tag());
        assertEquals("ID-Launchpad-1.2.3.apk", release.apkFileName());
        assertEquals("0123456", release.shortCommit());
        assertTrue(UpdateRelease.isTrustedUrl(release.url()));
        assertTrue(release.matchesHash("  " + sha.toUpperCase(java.util.Locale.ROOT) + "  "));
        assertFalse(release.matchesHash(null));
        assertTrue(release.matchesArtifact(42, "1.2.3", sha));
        assertFalse(release.matchesArtifact(41, "1.2.3", sha));
        assertTrue(release.hasSameCommit(" " + COMMIT.toUpperCase(java.util.Locale.ROOT) + " "));
        assertTrue(release.isNewerThan(41));
        assertFalse(release.isNewerThan(42));
        assertTrue(release.isSameOrOlder(42));
        assertFalse(release.isSameOrOlder(0));

        assertTrue(release.accepts(41, UpdateRelease.CERTIFICATE, UpdateRelease.PACKAGE,
                42, "1.2.3", false, UpdateRelease.CERTIFICATE));
        assertFalse(release.accepts(41, UpdateRelease.CERTIFICATE, UpdateRelease.PACKAGE,
                42, "1.2.3", true, UpdateRelease.CERTIFICATE));
        assertFalse(release.accepts(41, "bad-cert", UpdateRelease.PACKAGE,
                42, "1.2.3", false, UpdateRelease.CERTIFICATE));

        // Trailing garbage or wrong package fails closed.
        assertNull(UpdateRelease.parseOrNull(channelJson(42, "1.2.3", payload.length, sha) + " {}"));
        assertNull(UpdateRelease.parseOrNull(null));
        assertNull(UpdateRelease.parseOrNull("{}"));
    }

    @Test
    public void trustedUrlCooldownSchedulingAndProgressPercentEnforceBoundaries() {
        assertTrue(UpdateRelease.isTrustedUrl(
                "https://release-assets.githubusercontent.com/github-production-release-asset/123"));
        assertTrue(UpdateRelease.isTrustedUrl(
                "https://objects.githubusercontent.com/github-production-release-asset-2e65be/456"));
        assertFalse(UpdateRelease.isTrustedUrl("http://objects.githubusercontent.com/a"));
        assertFalse(UpdateRelease.isTrustedUrl("https://objects.githubusercontent.com/a/../b"));
        assertFalse(UpdateRelease.isTrustedUrl("https://objects.githubusercontent.com/a%2e%2e/b"));
        assertFalse(UpdateRelease.isTrustedUrl("https://objects.githubusercontent.com/a#frag"));
        assertFalse(UpdateRelease.isTrustedUrl("https://evil.example/developing-today/code"));
        assertFalse(UpdateRelease.isTrustedUrl(""));
        assertFalse(UpdateRelease.isTrustedUrl(null));

        assertEquals(UpdateRelease.CHECK_INTERVAL_OK_MS, UpdateRelease.checkIntervalMs(1000L, 1000L));
        assertEquals(UpdateRelease.CHECK_INTERVAL_RETRY_MS, UpdateRelease.checkIntervalMs(2000L, 1000L));
        assertEquals(Long.MAX_VALUE, UpdateRelease.nextCheckAt(Long.MAX_VALUE - 10L, Long.MAX_VALUE - 10L));
        assertEquals(0L, UpdateRelease.remainingCooldownMs(500L, 1000L, 1000L));
        assertEquals(-1L, UpdateRelease.millisUntilDue(false, 1000L, 1000L, 1000L));
        assertEquals(0L, UpdateRelease.millisUntilDue(true, 1000L + UpdateRelease.CHECK_INTERVAL_OK_MS, 1000L, 1000L));

        assertEquals(0, UpdateRelease.progressPercent(0L, 100L));
        assertEquals(0, UpdateRelease.progressPercent(10L, 0L));
        assertEquals(50, UpdateRelease.progressPercent(50L, 100L));
        assertEquals(100, UpdateRelease.progressPercent(150L, 100L));
        assertTrue(UpdateRelease.isRedirectStatus(302));
        assertTrue(UpdateRelease.isRedirectStatus(308));
        assertFalse(UpdateRelease.isRedirectStatus(200));
        assertTrue(UpdateRelease.isWithinSizeLimit(1L));
        assertFalse(UpdateRelease.isWithinSizeLimit(0L));
    }

    @Test
    public void verifyValidatesStreamLengthAndDigestAndReportsMonotonicProgress() throws Exception {
        byte[] payload = "verified-apk-stream-0442z".getBytes(StandardCharsets.UTF_8);
        String sha = UpdateRelease.hex(UpdateRelease.sha256().digest(payload));
        UpdateRelease release = UpdateRelease.parse(channelJson(7, "1.0.0", payload.length, sha));
        assertNotNull(release);

        ByteArrayOutputStream out = new ByteArrayOutputStream();
        List<Integer> percents = new ArrayList<Integer>();
        release.verify(new ByteArrayInputStream(payload), out, percents::add);
        assertArrayEquals(payload, out.toByteArray());
        assertFalse(percents.isEmpty());
        assertEquals(Integer.valueOf(100), percents.get(percents.size() - 1));

        // Corrupt byte fails checksum verification.
        byte[] corrupt = payload.clone();
        corrupt[0] ^= 0x01;
        try {
            release.verify(new ByteArrayInputStream(corrupt), null, null);
            fail("Expected checksum mismatch IOException");
        } catch (IOException expected) {
            assertTrue(expected.getMessage().contains("checksum"));
        }

        // Oversized stream fails before finishing.
        byte[] tooLong = new byte[payload.length + 1];
        System.arraycopy(payload, 0, tooLong, 0, payload.length);
        try {
            release.verify(new ByteArrayInputStream(tooLong), null, null);
            fail("Expected APK too large IOException");
        } catch (IOException expected) {
            assertTrue(expected.getMessage().contains("too large"));
        }
    }
}
