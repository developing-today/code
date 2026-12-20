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
import java.util.Random;

import static org.junit.Assert.*;

public final class UpdateReleaseTest {
    // NIST SHA-256("abc") and the published Launchpad certificate digest are independent oracles.
    private static final String ABC = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    private static final String SIGNER = "9f01e729f56ffc9cbc5bdf5c9eb616c66a99d2ca7d1db7e87d8df9226e87dba5";
    private static final String PACKAGE = "today.developing.id.launchpad";

    private JSONObject fixture() throws JSONException {
        return new JSONObject().put("schema", 1).put("package", PACKAGE).put("versionCode", 7)
                .put("versionName", "0.7.0").put("size", 3).put("sha256", ABC)
                .put("commit", "4c9a581113be6f0e411f089311bd353cc3147508");
    }

    @Test public void downloadAddressBelongsToTheVersionedCodeRelease() throws Exception {
        String metadata = fixture().put("url", "https://elsewhere.example/file.apk").toString();
        UpdateRelease release = UpdateRelease.parse(metadata);
        assertEquals("https://github.com/developing-today/code/releases/download/id-launchpad-v0.7.0/ID-Launchpad-0.7.0.apk",
                release.url());
        assertTrue(UpdateRelease.trusted(new URL(release.url())));
        assertEquals(metadata, release.metadata());
        assertTrue(UpdateRelease.trusted(new URL("https://release-assets.githubusercontent.com/path?sig=abcd")));
        for (String unsafe : new String[]{"http://release-assets.githubusercontent.com/",
                "https://github.com/another/project", "https://release-assets.githubusercontent.com.evil.example/path",
                "https://a@release-assets.githubusercontent.com/", "https://objects.githubusercontent.com:8080/path",
                "https://github.com@evil.example/", "file:///tmp/test.apk"}) {
            assertFalse(unsafe, UpdateRelease.trusted(new URL(unsafe)));
        }
    }

    @Test public void channelSchemaRejectsMalformedAndOverlargeVersionsBeforeDownload() throws Exception {
        for (Object[] entry : new Object[][]{
                {"versionName", "../7"}, {"versionName", "1.2.3-beta"}, {"versionName", "0.7.0/abc"},
                {"versionName", "1.02.3"}, {"versionName", JSONObject.NULL}, {"package", PACKAGE + ".debug"},
                {"schema", 2}, {"versionCode", 0}, {"versionCode", 2100000001L}, {"versionCode", "7"},
                {"versionCode", 7.5}, {"size", -2}, {"size", 0}, {"size", 128 * 1024 * 1024 + 1},
                {"size", 4294967299L}, {"commit", ABC}, {"sha256", ABC.substring(1)}, {"sha256", "z" + ABC.substring(1)}
        }) {
            String json = fixture().put((String) entry[0], entry[1]).toString();
            assertThrows(json, JSONException.class, () -> UpdateRelease.parse(json));
        }
        JSONObject incomplete = fixture();
        incomplete.remove("commit");
        assertThrows(JSONException.class, () -> UpdateRelease.parse(incomplete.toString()));
        assertThrows(JSONException.class, () -> UpdateRelease.parse(fixture().toString() + "{}"));
        assertThrows(JSONException.class, () -> UpdateRelease.parse(fixture().toString() + " ".repeat(4096)));
    }

    @Test public void onlyTheNewerExactReleaseAndSinglePinnedSignerMayInstall() throws Exception {
        UpdateRelease release = UpdateRelease.parse(fixture().toString());
        assertTrue(release.accepts(6, SIGNER, PACKAGE, 7, "0.7.0", false, SIGNER));
        assertFalse(release.accepts(6, SIGNER, PACKAGE + ".debug", 7, "0.7.0", false, SIGNER));
        assertFalse(release.accepts(6, SIGNER, PACKAGE, 7, "0.7.0", true, SIGNER));
        assertFalse(release.accepts(6, SIGNER, PACKAGE, 7, "0.7.1", false, SIGNER));
        assertFalse(release.accepts(6, SIGNER, PACKAGE, 7, "0.7.0", false, null));
        assertFalse(release.accepts(6, SIGNER, PACKAGE, 7, "0.7.0", false, ABC));
        assertFalse(release.accepts(6, ABC, PACKAGE, 7, "0.7.0", false, ABC));
        assertFalse(release.accepts(6, ABC, PACKAGE, 7, "0.7.0", false, SIGNER));
        // Invariant over installed, advertised and downloaded triples, including 64-bit APK codes.
        Random random = new Random(1751);
        for (int i = 0; i < 2048; i++) {
            int advertised = 1 + random.nextInt(2_100_000_000);
            long installed = (long) advertised + random.nextInt(3) - 1;
            long apk = (long) advertised + (random.nextBoolean() ? 0 : 1L << 32);
            UpdateRelease next = UpdateRelease.parse(fixture().put("versionCode", advertised).toString());
            assertEquals(installed > 0 && installed < advertised && apk == advertised,
                    next.accepts(installed, SIGNER, PACKAGE, apk, "0.7.0", false, SIGNER));
        }
    }

    @Test public void digestAndExactLengthAreBothRequiredAndWritesAreBounded() throws Exception {
        UpdateRelease release = UpdateRelease.parse(fixture().toString());
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        List<Integer> progress = new ArrayList<>();
        release.verify(input("abc"), out, progress::add);
        assertEquals("abc", out.toString("UTF-8"));
        assertEquals(Integer.valueOf(100), progress.get(progress.size() - 1));
        release.verify(input("abc"), null, null);
        for (String bytes : new String[]{"", "ab", "abcd", "abd"}) {
            out.reset();
            assertThrows(IOException.class, () -> release.verify(input(bytes), out, null));
            assertTrue(out.size() <= release.size);
        }
    }

    private static ByteArrayInputStream input(String data) {
        return new ByteArrayInputStream(data.getBytes(StandardCharsets.UTF_8));
    }

    @Test public void automaticChecksRespectOptOutDailyCadenceAndFailureBackoff() {
        long hour = 3_600_000, start = 123456789;
        assertTrue(UpdateRelease.due(true, start, 0, 0));
        assertFalse(UpdateRelease.due(false, start, 0, 0));
        assertFalse(UpdateRelease.due(true, start + 24 * hour - 1, start, start));
        assertTrue(UpdateRelease.due(true, start + 24 * hour, start, start));
        assertFalse(UpdateRelease.due(true, start + hour - 1, start, start - 1));
        assertTrue(UpdateRelease.due(true, start + hour, start, start - 1));
        assertTrue(UpdateRelease.due(true, start - 1, start, start));
    }

    @Test public void nullUrlNullStreamAndOversizedUtf8MetadataFailClosed() throws Exception {
        assertFalse(UpdateRelease.trusted(null));
        UpdateRelease release = UpdateRelease.parse(fixture().toString());
        assertThrows(IOException.class, () -> release.verify(null, null, null));
        // 2000 3-byte UTF-8 chars (< 4096 UTF-16 chars, > 4096 UTF-8 bytes) must be rejected.
        String multiBytePadding = "\u2603".repeat(2000);
        String overUtf8 = fixture().put("notes", multiBytePadding).toString();
        assertTrue(overUtf8.length() < 4096);
        assertThrows(JSONException.class, () -> UpdateRelease.parse(overUtf8));
    }
}
