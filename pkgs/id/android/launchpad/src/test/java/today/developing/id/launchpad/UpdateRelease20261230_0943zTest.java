package today.developing.id.launchpad;

import org.json.JSONException;
import org.junit.Test;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

/**
 * Pure JVM unit tests for {@link UpdateRelease} parsing, URL trust, cooldowns, and stream verification.
 * Refs #11820.
 */
public final class UpdateRelease20261230_0943zTest {

    private static final String SAMPLE_COMMIT = "0123456789abcdef0123456789abcdef01234567";
    private static final String SAMPLE_HASH =
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    private static String channelJson(int code, String version, int size, String sha256) {
        return "{"
                + "\"schema\":1,"
                + "\"package\":\"" + UpdateRelease.PACKAGE + "\","
                + "\"versionCode\":" + code + ","
                + "\"versionName\":\"" + version + "\","
                + "\"size\":" + size + ","
                + "\"sha256\":\"" + sha256 + "\","
                + "\"commit\":\"" + SAMPLE_COMMIT + "\""
                + "}";
    }

    @Test
    public void parseValidChannelAndDerivedAccessors() throws JSONException {
        String raw = channelJson(42, "1.2.3", 2 * 1024 * 1024, SAMPLE_HASH);
        UpdateRelease release = UpdateRelease.parse(raw);
        assertEquals(42, release.code);
        assertEquals("1.2.3", release.version);
        assertEquals(2 * 1024 * 1024, release.size);
        assertEquals(raw, release.metadata());
        assertEquals("id-launchpad-v1.2.3", release.tag());
        assertEquals("ID-Launchpad-1.2.3.apk", release.apkFileName());
        assertEquals("0123456", release.shortCommit());
        assertEquals(
                "https://github.com/developing-today/code/releases/download/id-launchpad-v1.2.3/ID-Launchpad-1.2.3.apk",
                release.url()
        );
        assertEquals("2.0 MiB", release.formattedSize());
        assertTrue(release.isNewerThan(41L));
        assertFalse(release.isNewerThan(42L));
        assertFalse(release.isNewerThan(0L));
        assertTrue(release.isSameOrOlder(42L));
        assertFalse(release.isSameOrOlder(41L));
        assertTrue(release.matchesHash("  " + SAMPLE_HASH.toUpperCase(java.util.Locale.ROOT) + "\n"));
        assertFalse(release.matchesHash(null));
        assertTrue(release.matchesArtifact(42L, "1.2.3", SAMPLE_HASH));
        assertFalse(release.matchesArtifact(41L, "1.2.3", SAMPLE_HASH));
        assertTrue(release.hasSameCommit(" " + SAMPLE_COMMIT.toUpperCase(java.util.Locale.ROOT) + " "));
        assertFalse(release.hasSameCommit(null));
    }

    @Test
    public void parseRejectsMalformedOversizedAndWrongChannelInputs() {
        assertNull(UpdateRelease.parseOrNull(null));
        assertNull(UpdateRelease.parseOrNull("not-json"));
        assertNull(UpdateRelease.parseOrNull(channelJson(10, "1.2.3", 512, SAMPLE_HASH) + " extra"));
        assertNull(UpdateRelease.parseOrNull(channelJson(10, "01.2.3", 512, SAMPLE_HASH)));
        assertNull(UpdateRelease.parseOrNull(channelJson(0, "1.2.3", 512, SAMPLE_HASH)));
        assertNull(UpdateRelease.parseOrNull(channelJson(10, "1.2.3", 512, "deadbeef")));

        String wrongPkg = channelJson(10, "1.2.3", 512, SAMPLE_HASH)
                .replace(UpdateRelease.PACKAGE, "com.example.other");
        assertNull(UpdateRelease.parseOrNull(wrongPkg));

        assertTrue(UpdateRelease.isWithinSizeLimit(1L));
        assertTrue(UpdateRelease.isWithinSizeLimit(128L * 1024L * 1024L));
        assertFalse(UpdateRelease.isWithinSizeLimit(0L));
        assertFalse(UpdateRelease.isWithinSizeLimit(128L * 1024L * 1024L + 1L));
    }

    @Test
    public void acceptsRequiresExactSignerNonDebuggableAndNewerVersion() throws JSONException {
        UpdateRelease release = UpdateRelease.parse(channelJson(20, "2.0.0", 2048, SAMPLE_HASH));
        assertEquals("2 KiB", release.formattedSize());

        assertTrue(release.accepts(
                19L, UpdateRelease.CERTIFICATE, UpdateRelease.PACKAGE, 20L, "2.0.0", false, UpdateRelease.CERTIFICATE
        ));
        assertFalse(release.accepts(
                20L, UpdateRelease.CERTIFICATE, UpdateRelease.PACKAGE, 20L, "2.0.0", false, UpdateRelease.CERTIFICATE
        ));
        assertFalse(release.accepts(
                19L, UpdateRelease.CERTIFICATE, UpdateRelease.PACKAGE, 20L, "2.0.0", true, UpdateRelease.CERTIFICATE
        ));
        assertFalse(release.accepts(
                19L, "wrong", UpdateRelease.PACKAGE, 20L, "2.0.0", false, UpdateRelease.CERTIFICATE
        ));
        assertFalse(release.accepts(
                19L, UpdateRelease.CERTIFICATE, UpdateRelease.PACKAGE, 20L, "2.0.0", false, "wrong"
        ));
        assertFalse(release.accepts(
                19L, UpdateRelease.CERTIFICATE, "other.pkg", 20L, "2.0.0", false, UpdateRelease.CERTIFICATE
        ));
    }

    @Test
    public void trustedUrlAllowlistRejectsTraversalFragmentsAndUntrustedHosts() {
        assertTrue(UpdateRelease.isTrustedUrl(
                "https://github.com/developing-today/code/releases/download/id-launchpad-v1.0.0/ID-Launchpad-1.0.0.apk"
        ));
        assertTrue(UpdateRelease.isTrustedUrl(
                "https://release-assets.githubusercontent.com/github-production-release-asset/12345"
        ));
        assertTrue(UpdateRelease.isTrustedUrl(
                "https://objects.githubusercontent.com/github-production-release-asset/67890"
        ));

        assertFalse(UpdateRelease.isTrustedUrl(null));
        assertFalse(UpdateRelease.isTrustedUrl(""));
        assertFalse(UpdateRelease.isTrustedUrl(
                "http://github.com/developing-today/code/releases/download/id-launchpad-v1.0.0/a.apk"
        ));
        assertFalse(UpdateRelease.isTrustedUrl(
                "https://evil.example.com/developing-today/code/releases/download/a.apk"
        ));
        assertFalse(UpdateRelease.isTrustedUrl(
                "https://github.com:443/developing-today/code/releases/download/a.apk"
        ));
        assertFalse(UpdateRelease.isTrustedUrl(
                "https://github.com/developing-today/code/releases/download/a.apk#frag"
        ));
        assertFalse(UpdateRelease.isTrustedUrl(
                "https://github.com/developing-today/code/releases/download/../other/a.apk"
        ));
        assertFalse(UpdateRelease.isTrustedUrl(
                "https://github.com/developing-today/code/releases/download/%2e%2e/a.apk"
        ));
    }

    @Test
    public void cooldownSchedulingRedirectsAndProgressPercent() {
        long t0 = 1_000_000L;
        assertEquals(UpdateRelease.CHECK_INTERVAL_OK_MS, UpdateRelease.checkIntervalMs(t0, t0));
        assertEquals(UpdateRelease.CHECK_INTERVAL_RETRY_MS, UpdateRelease.checkIntervalMs(t0, t0 - 1L));
        assertEquals(0L, UpdateRelease.nextCheckAt(0L, 0L));
        assertEquals(t0 + UpdateRelease.CHECK_INTERVAL_OK_MS, UpdateRelease.nextCheckAt(t0, t0));
        assertEquals(1_000L, UpdateRelease.remainingCooldownMs(t0 + UpdateRelease.CHECK_INTERVAL_OK_MS - 1_000L, t0, t0));
        assertEquals(0L, UpdateRelease.remainingCooldownMs(t0 - 10L, t0, t0));
        assertEquals(-1L, UpdateRelease.millisUntilDue(false, t0, t0, t0));
        assertFalse(UpdateRelease.due(false, t0 + UpdateRelease.CHECK_INTERVAL_OK_MS, t0, t0));
        assertTrue(UpdateRelease.due(true, t0 + UpdateRelease.CHECK_INTERVAL_OK_MS, t0, t0));

        assertTrue(UpdateRelease.isRedirectStatus(301));
        assertTrue(UpdateRelease.isRedirectStatus(302));
        assertTrue(UpdateRelease.isRedirectStatus(303));
        assertTrue(UpdateRelease.isRedirectStatus(307));
        assertTrue(UpdateRelease.isRedirectStatus(308));
        assertFalse(UpdateRelease.isRedirectStatus(200));
        assertFalse(UpdateRelease.isRedirectStatus(404));

        assertEquals(0, UpdateRelease.progressPercent(0L, 100L));
        assertEquals(0, UpdateRelease.progressPercent(50L, 0L));
        assertEquals(50, UpdateRelease.progressPercent(50L, 100L));
        assertEquals(100, UpdateRelease.progressPercent(150L, 100L));
    }

    @Test
    public void verifyValidatesSha256ExactSizeAndRejectsTamperedOrOversizedStreams() throws Exception {
        // SHA-256("abc") == ba7816bf...15ad (SAMPLE_HASH), length 3 bytes.
        UpdateRelease release = UpdateRelease.parse(channelJson(5, "0.1.0", 3, SAMPLE_HASH));
        assertNotNull(release);
        assertEquals("3 B", release.formattedSize());

        ByteArrayOutputStream out = new ByteArrayOutputStream();
        List<Integer> ticks = new ArrayList<Integer>();
        release.verify(
                new ByteArrayInputStream("abc".getBytes(StandardCharsets.UTF_8)),
                out,
                ticks::add
        );
        assertEquals("abc", new String(out.toByteArray(), StandardCharsets.UTF_8));
        assertEquals(1, ticks.size());
        assertEquals(Integer.valueOf(100), ticks.get(0));

        try {
            release.verify(new ByteArrayInputStream("abd".getBytes(StandardCharsets.UTF_8)), null, null);
            fail("Expected checksum mismatch IOException");
        } catch (IOException expected) {
            assertTrue(expected.getMessage().contains("checksum"));
        }

        try {
            release.verify(new ByteArrayInputStream("abcd".getBytes(StandardCharsets.UTF_8)), null, null);
            fail("Expected oversized stream IOException");
        } catch (IOException expected) {
            assertTrue(expected.getMessage().contains("too large"));
        }

        try {
            release.verify(null, null, null);
            fail("Expected missing stream IOException");
        } catch (IOException expected) {
            assertTrue(expected.getMessage().contains("Missing"));
        }
    }
}
