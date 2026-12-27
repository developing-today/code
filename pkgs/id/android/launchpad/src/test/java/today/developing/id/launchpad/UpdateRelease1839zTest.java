package today.developing.id.launchpad;

import org.json.JSONException;
import org.json.JSONObject;
import org.junit.Test;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertThrows;
import static org.junit.Assert.assertTrue;

/**
 * Pure JVM security, scheduling, and streaming-verification tests for {@link UpdateRelease} (#28041).
 */
public final class UpdateRelease1839zTest {
    private static final String ABC_SHA256 = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    private static final String COMMIT = "4c9a581113be6f0e411f089311bd353cc3147508";

    private JSONObject validJson() throws JSONException {
        return new JSONObject()
                .put("schema", 1)
                .put("package", UpdateRelease.PACKAGE)
                .put("versionCode", 42)
                .put("versionName", "1.2.3")
                .put("size", 3)
                .put("sha256", ABC_SHA256)
                .put("commit", COMMIT);
    }

    @Test
    public void parseOrNullAndDerivedMetadataFieldsMatchReleaseContract() throws Exception {
        String raw = validJson().toString();
        UpdateRelease release = UpdateRelease.parseOrNull(raw);
        assertNotNull(release);
        assertEquals("id-launchpad-v1.2.3", release.tag());
        assertEquals("ID-Launchpad-1.2.3.apk", release.apkFileName());
        assertEquals("4c9a581", release.shortCommit());
        assertEquals("https://github.com/developing-today/code/releases/download/id-launchpad-v1.2.3/ID-Launchpad-1.2.3.apk",
                release.url());
        assertEquals("3 B", release.formattedSize());

        assertTrue(release.isNewerThan(41));
        assertFalse(release.isNewerThan(42));
        assertFalse(release.isNewerThan(0));
        assertTrue(release.isSameOrOlder(42));
        assertTrue(release.isSameOrOlder(99));
        assertFalse(release.isSameOrOlder(41));

        assertTrue(release.matchesHash("  " + ABC_SHA256.toUpperCase(java.util.Locale.ROOT) + " \n"));
        assertFalse(release.matchesHash(null));
        assertTrue(release.matchesArtifact(42, "1.2.3", ABC_SHA256));
        assertFalse(release.matchesArtifact(42, "1.2.4", ABC_SHA256));
        assertTrue(release.hasSameCommit(" " + COMMIT.toUpperCase(java.util.Locale.ROOT) + " "));
        assertFalse(release.hasSameCommit(null));

        assertNull(UpdateRelease.parseOrNull(null));
        assertNull(UpdateRelease.parseOrNull("not-json"));
        assertNull(UpdateRelease.parseOrNull(raw + " trailing"));
    }

    @Test
    public void formattedSizeAndSizeLimitHandleBoundaries() throws Exception {
        UpdateRelease kib = UpdateRelease.parse(validJson().put("size", 2048).toString());
        assertEquals("2 KiB", kib.formattedSize());

        UpdateRelease mib = UpdateRelease.parse(validJson().put("size", 3 * 1024 * 1024).toString());
        assertEquals("3.0 MiB", mib.formattedSize());

        assertTrue(UpdateRelease.isWithinSizeLimit(1));
        assertTrue(UpdateRelease.isWithinSizeLimit(128L * 1024 * 1024));
        assertFalse(UpdateRelease.isWithinSizeLimit(0));
        assertFalse(UpdateRelease.isWithinSizeLimit(-1));
        assertFalse(UpdateRelease.isWithinSizeLimit(128L * 1024 * 1024 + 1));
    }

    @Test
    public void acceptsGateEnforcesSignerPackageNonDebuggableAndVersion() throws Exception {
        UpdateRelease release = UpdateRelease.parse(validJson().toString());
        assertTrue(release.accepts(41, UpdateRelease.CERTIFICATE, UpdateRelease.PACKAGE, 42, "1.2.3", false, UpdateRelease.CERTIFICATE));
        assertFalse(release.accepts(42, UpdateRelease.CERTIFICATE, UpdateRelease.PACKAGE, 42, "1.2.3", false, UpdateRelease.CERTIFICATE));
        assertFalse(release.accepts(41, UpdateRelease.CERTIFICATE, UpdateRelease.PACKAGE, 42, "1.2.3", true, UpdateRelease.CERTIFICATE));
        assertFalse(release.accepts(41, "deadbeef", UpdateRelease.PACKAGE, 42, "1.2.3", false, UpdateRelease.CERTIFICATE));
        assertFalse(release.accepts(41, UpdateRelease.CERTIFICATE, UpdateRelease.PACKAGE, 42, "1.2.3", false, "deadbeef"));
        assertFalse(release.accepts(41, UpdateRelease.CERTIFICATE, "other.pkg", 42, "1.2.3", false, UpdateRelease.CERTIFICATE));
    }

    @Test
    public void trustedUrlGuardsRejectTraversalEncodingUserinfoPortsAndUntrustedHosts() throws Exception {
        assertTrue(UpdateRelease.isTrustedUrl("https://github.com/developing-today/code/releases/download/id-launchpad-v1.2.3/ID-Launchpad-1.2.3.apk"));
        assertTrue(UpdateRelease.isTrustedUrl("https://release-assets.githubusercontent.com/assets/123?sig=ok"));
        assertTrue(UpdateRelease.isTrustedUrl("https://objects.githubusercontent.com/github-production-release-asset/123"));

        assertFalse(UpdateRelease.isTrustedUrl(null));
        assertFalse(UpdateRelease.isTrustedUrl(""));
        assertFalse(UpdateRelease.isTrustedUrl("not a url"));
        assertFalse(UpdateRelease.isTrustedUrl("http://objects.githubusercontent.com/a"));
        assertFalse(UpdateRelease.isTrustedUrl("https://objects.githubusercontent.com:443/a"));
        assertFalse(UpdateRelease.isTrustedUrl("https://user@objects.githubusercontent.com/a"));
        assertFalse(UpdateRelease.isTrustedUrl("https://objects.githubusercontent.com/a#frag"));
        assertFalse(UpdateRelease.isTrustedUrl("https://objects.githubusercontent.com/a%2eb/c"));
        assertFalse(UpdateRelease.isTrustedUrl("https://objects.githubusercontent.com/a%2Fb/c"));
        assertFalse(UpdateRelease.isTrustedUrl("https://objects.githubusercontent.com/a%5cb/c"));
        assertFalse(UpdateRelease.isTrustedUrl("https://objects.githubusercontent.com/a//b"));
        assertFalse(UpdateRelease.trusted(new URL("https://evil.example/developing-today/code/releases/download/a")));
    }

    @Test
    public void schedulingCooldownOverflowAndRedirectsBehaveDeterministically() {
        long ok = UpdateRelease.CHECK_INTERVAL_OK_MS;
        long retry = UpdateRelease.CHECK_INTERVAL_RETRY_MS;

        assertEquals(ok, UpdateRelease.checkIntervalMs(1000L, 1000L));
        assertEquals(retry, UpdateRelease.checkIntervalMs(2000L, 1000L));
        assertEquals(0L, UpdateRelease.nextCheckAt(0L, 0L));
        assertEquals(Long.MAX_VALUE, UpdateRelease.nextCheckAt(Long.MAX_VALUE - 10L, Long.MAX_VALUE - 10L));

        assertEquals(ok - 500L, UpdateRelease.millisUntilNextCheck(1500L, 1000L, 1000L));
        assertEquals(ok - 500L, UpdateRelease.remainingCooldownMs(1500L, 1000L, 1000L));
        assertEquals(0L, UpdateRelease.remainingCooldownMs(900L, 1000L, 1000L));
        assertEquals(0L, UpdateRelease.millisUntilNextCheck(1000L + ok, 1000L, 1000L));

        assertFalse(UpdateRelease.due(false, 1000L + ok, 1000L, 1000L));
        assertEquals(-1L, UpdateRelease.millisUntilDue(false, 1000L, 1000L, 1000L));
        assertTrue(UpdateRelease.due(true, 1000L + ok, 1000L, 1000L));
        assertEquals(0L, UpdateRelease.millisUntilDue(true, 1000L + ok, 1000L, 1000L));
        assertEquals(retry - 100L, UpdateRelease.millisUntilDue(true, 2100L, 2000L, 1000L));

        for (int status : new int[]{301, 302, 303, 307, 308}) {
            assertTrue(UpdateRelease.isRedirectStatus(status));
        }
        for (int status : new int[]{200, 204, 304, 404, 500}) {
            assertFalse(UpdateRelease.isRedirectStatus(status));
        }

        assertEquals(0, UpdateRelease.progressPercent(0, 100));
        assertEquals(0, UpdateRelease.progressPercent(50, 0));
        assertEquals(50, UpdateRelease.progressPercent(50, 100));
        assertEquals(100, UpdateRelease.progressPercent(150, 100));
    }

    @Test
    public void verifyValidatesStreamingSha256SizeAndReportsProgress() throws Exception {
        UpdateRelease release = UpdateRelease.parse(validJson().toString());
        byte[] payload = "abc".getBytes(StandardCharsets.UTF_8);
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        List<Integer> progress = new ArrayList<Integer>();

        release.verify(new ByteArrayInputStream(payload), out, progress::add);
        assertArrayEquals(payload, out.toByteArray());
        assertEquals(1, progress.size());
        assertEquals(Integer.valueOf(100), progress.get(0));

        assertThrows(IOException.class, () -> release.verify(null, null, null));
        assertThrows(IOException.class, () -> release.verify(
                new ByteArrayInputStream("ab".getBytes(StandardCharsets.UTF_8)), null, null));
        assertThrows(IOException.class, () -> release.verify(
                new ByteArrayInputStream("abcd".getBytes(StandardCharsets.UTF_8)), null, null));
        assertThrows(IOException.class, () -> release.verify(
                new ByteArrayInputStream("abd".getBytes(StandardCharsets.UTF_8)), null, null));
    }
}
