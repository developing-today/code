package today.developing.id.launchpad;

import org.json.JSONException;
import org.json.JSONObject;
import org.junit.Test;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;

import static org.junit.Assert.*;

/**
 * Channel validation, trusted CDN URL fail-closed checks, cooldown math, and
 * streaming SHA-256 verification tests for UpdateRelease (#20785).
 */
public class UpdateRelease0258zTest {
    private static final String COMMIT = "0123456789abcdef0123456789abcdef01234567";

    private static String metadata(int code, String version, int size, String sha256) throws JSONException {
        return new JSONObject()
                .put("schema", 1)
                .put("package", UpdateRelease.PACKAGE)
                .put("versionCode", code)
                .put("versionName", version)
                .put("size", size)
                .put("sha256", sha256)
                .put("commit", COMMIT)
                .toString();
    }

    @Test
    public void parseRejectsInvalidSchemaTrailingTokensAndOutOfBoundsFields() throws Exception {
        byte[] payload = "apk-bytes".getBytes(StandardCharsets.UTF_8);
        String hash = UpdateRelease.hex(UpdateRelease.sha256().digest(payload));
        String validJson = metadata(42, "1.2.3", payload.length, hash);

        UpdateRelease release = UpdateRelease.parse(validJson);
        assertEquals("id-launchpad-v1.2.3", release.tag());
        assertEquals("ID-Launchpad-1.2.3.apk", release.apkFileName());
        assertEquals("0123456", release.shortCommit());
        assertTrue(release.matchesHash("  " + hash.toUpperCase() + " "));
        assertTrue(release.hasSameCommit(COMMIT.toUpperCase()));
        assertTrue(release.matchesArtifact(42, "1.2.3", hash));
        assertTrue(release.isNewerThan(41));
        assertTrue(release.isSameOrOlder(42));
        assertEquals(payload.length + " B", release.formattedSize());

        // Trailing garbage, leading-zero semver, wrong schema, or oversized text fail closed.
        assertNull(UpdateRelease.parseOrNull(null));
        assertNull(UpdateRelease.parseOrNull(validJson + " trailing"));
        assertNull(UpdateRelease.parseOrNull(metadata(0, "1.2.3", payload.length, hash)));
        assertNull(UpdateRelease.parseOrNull(metadata(42, "01.2.3", payload.length, hash)));
        assertNull(UpdateRelease.parseOrNull(metadata(42, "1.2.3", 0, hash)));
        assertNull(UpdateRelease.parseOrNull(metadata(42, "1.2.3", payload.length, hash.toUpperCase())));

        // accepts() rejects debuggable APKs, wrong signer, wrong package, or downgrades.
        assertTrue(release.accepts(41, UpdateRelease.CERTIFICATE, UpdateRelease.PACKAGE,
                42, "1.2.3", false, UpdateRelease.CERTIFICATE));
        assertFalse(release.accepts(41, UpdateRelease.CERTIFICATE, UpdateRelease.PACKAGE,
                42, "1.2.3", true, UpdateRelease.CERTIFICATE));
        assertFalse(release.accepts(42, UpdateRelease.CERTIFICATE, UpdateRelease.PACKAGE,
                42, "1.2.3", false, UpdateRelease.CERTIFICATE));
        assertFalse(release.accepts(41, UpdateRelease.CERTIFICATE, "other.pkg",
                42, "1.2.3", false, UpdateRelease.CERTIFICATE));
        assertFalse(release.accepts(41, "deadbeef", UpdateRelease.PACKAGE,
                42, "1.2.3", false, UpdateRelease.CERTIFICATE));
    }

    @Test
    public void isTrustedUrlAllowsPinnedReleaseHostsAndRejectsTraversalOrLookalikes() {
        assertTrue(UpdateRelease.isTrustedUrl(
                "https://github.com/developing-today/code/releases/download/id-launchpad-v1.0.0/ID-Launchpad-1.0.0.apk"));
        assertTrue(UpdateRelease.isTrustedUrl(
                "https://release-assets.githubusercontent.com/github-production-release-asset/123"));
        assertTrue(UpdateRelease.isTrustedUrl(
                "https://objects.githubusercontent.com/github-production-release-asset/456"));

        String[] untrusted = new String[] {
                null,
                "",
                "http://github.com/developing-today/code/releases/download/id-launchpad-v1.0.0/a.apk",
                "https://github.com/other-org/code/releases/download/v1/a.apk",
                "https://github.com:443/developing-today/code/releases/download/v1/a.apk",
                "https://user@objects.githubusercontent.com/file",
                "https://objects.githubusercontent.com/a/..%2fb",
                "https://objects.githubusercontent.com/a/%2e%2e/b",
                "https://objects.githubusercontent.com/a//b",
                "https://objects.githubusercontent.com/a#frag",
                "https://evil-objects.githubusercontent.com.attacker.tld/a"
        };
        for (String url : untrusted) {
            assertFalse("Expected untrusted URL: " + url, UpdateRelease.isTrustedUrl(url));
        }
    }

    @Test
    public void cooldownScheduleAndProgressHelpersHandleSaturationAndEdgeCases() {
        assertEquals(UpdateRelease.CHECK_INTERVAL_OK_MS, UpdateRelease.checkIntervalMs(1000L, 1000L));
        assertEquals(UpdateRelease.CHECK_INTERVAL_RETRY_MS, UpdateRelease.checkIntervalMs(2000L, 1000L));
        assertEquals(Long.MAX_VALUE, UpdateRelease.nextCheckAt(Long.MAX_VALUE - 10L, Long.MAX_VALUE - 10L));
        assertEquals(0L, UpdateRelease.remainingCooldownMs(500L, 1000L, 1000L));
        assertEquals(-1L, UpdateRelease.millisUntilDue(false, 1000L, 1000L, 1000L));
        assertTrue(UpdateRelease.due(true, 1000L + UpdateRelease.CHECK_INTERVAL_RETRY_MS, 1000L, 500L));

        assertTrue(UpdateRelease.isRedirectStatus(302));
        assertTrue(UpdateRelease.isRedirectStatus(308));
        assertFalse(UpdateRelease.isRedirectStatus(200));

        assertEquals(0, UpdateRelease.progressPercent(0, 100));
        assertEquals(0, UpdateRelease.progressPercent(50, 0));
        assertEquals(50, UpdateRelease.progressPercent(50, 100));
        assertEquals(100, UpdateRelease.progressPercent(150, 100));
    }

    @Test
    public void verifyStreamsExactBytesAndFailsClosedOnTruncationOversizeOrChecksumMismatch() throws Exception {
        byte[] payload = new byte[1024];
        for (int i = 0; i < payload.length; i++) payload[i] = (byte) (i & 0xff);
        String hash = UpdateRelease.hex(UpdateRelease.sha256().digest(payload));
        UpdateRelease release = UpdateRelease.parse(metadata(50, "2.0.0", payload.length, hash));

        ByteArrayOutputStream copied = new ByteArrayOutputStream();
        List<Integer> progress = new ArrayList<>();
        release.verify(new ByteArrayInputStream(payload), copied, progress::add);
        assertArrayEquals(payload, copied.toByteArray());
        assertFalse(progress.isEmpty());
        assertEquals(Integer.valueOf(100), progress.get(progress.size() - 1));

        // Null stream -> IOException
        try {
            release.verify(null, null, null);
            fail("Expected IOException for null stream");
        } catch (IOException expected) {
            assertTrue(expected.getMessage().contains("Missing"));
        }

        // Truncated stream -> IOException
        try {
            release.verify(new ByteArrayInputStream(new byte[512]), null, null);
            fail("Expected IOException for truncated stream");
        } catch (IOException expected) {
            assertTrue(expected.getMessage().contains("checksum"));
        }

        // Oversized stream -> IOException
        try {
            release.verify(new ByteArrayInputStream(new byte[payload.length + 1]), null, null);
            fail("Expected IOException for oversized stream");
        } catch (IOException expected) {
            assertTrue(expected.getMessage().contains("too large"));
        }

        // Flipped bit -> IOException
        byte[] corrupted = payload.clone();
        corrupted[10] ^= 0x01;
        try {
            release.verify(new ByteArrayInputStream(corrupted), null, null);
            fail("Expected IOException for corrupted payload");
        } catch (IOException expected) {
            assertTrue(expected.getMessage().contains("checksum"));
        }
    }
}
