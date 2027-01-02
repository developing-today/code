package today.developing.id.launchpad;

import org.json.JSONException;
import org.json.JSONObject;
import org.junit.Test;

import java.text.DateFormat;
import java.text.SimpleDateFormat;
import java.util.Date;
import java.util.Locale;
import java.util.TimeZone;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

/** Pure JVM contract tests for Android Launchpad AppUpdates (Lane B 20261231-2222z; Refs #26011). */
public final class AppUpdates2222zTest {
    private static final String SHA_A =
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    private static final String SHA_B =
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1";

    private static UpdateRelease makeRelease(int code, String version, long size, String sha)
            throws JSONException {
        return UpdateRelease.parse(new JSONObject()
                .put("schema", 1)
                .put("package", UpdateRelease.PACKAGE)
                .put("versionCode", code)
                .put("versionName", version)
                .put("size", size)
                .put("sha256", sha)
                .put("commit", "4c9a581113be6f0e411f089311bd353cc3147508")
                .toString());
    }

    @Test
    public void actionLabelDistinguishesCachedInstallFromLocaleFormattedDownload() throws JSONException {
        UpdateRelease rel = makeRelease(12, "1.4.2", 14_500_000L, SHA_A);
        assertEquals("", AppUpdates.actionLabel(null, false, Locale.US));
        assertEquals("", AppUpdates.actionLabel(null, true, Locale.US));
        assertEquals("Install 1.4.2", AppUpdates.actionLabel(rel, true, Locale.US));
        assertEquals("Download 1.4.2 \u00b7 14.5 MB", AppUpdates.actionLabel(rel, false, Locale.US));
        assertEquals("Download 1.4.2 \u00b7 14,5 MB", AppUpdates.actionLabel(rel, false, Locale.GERMANY));
    }

    @Test
    public void installedCaptionHandlesNullAndConcreteVersions() {
        assertEquals("Installed \u00b7 ID Launchpad ", AppUpdates.installedCaption(null));
        assertEquals("Installed \u00b7 ID Launchpad 0.9.3", AppUpdates.installedCaption("0.9.3"));
    }

    @Test
    public void badgeLabelsAndDescriptionsFlipAtInstalledCodeBoundary() throws JSONException {
        UpdateRelease rel = makeRelease(20, "2.0.0", 8_000_000L, SHA_A);
        assertTrue(AppUpdates.isUpdateAvailable(rel, 19));
        assertEquals("\u2191 Update", AppUpdates.badgeLabel(rel, 19));
        assertEquals("Update Launchpad to 2.0.0", AppUpdates.badgeDescription(rel, 19));

        assertFalse(AppUpdates.isUpdateAvailable(rel, 20));
        assertEquals("Updates", AppUpdates.badgeLabel(rel, 20));
        assertEquals("App updates", AppUpdates.badgeDescription(rel, 20));

        assertFalse(AppUpdates.isUpdateAvailable(rel, 21));
        assertEquals("Updates", AppUpdates.badgeLabel(null, 0));
        assertEquals("App updates", AppUpdates.badgeDescription(null, 0));
    }

    @Test
    public void shouldResumeInstallRequiresMatchingHashAndNewerCode() throws JSONException {
        UpdateRelease rel = makeRelease(15, "1.5.0", 5_200_000L, SHA_A);
        assertTrue(AppUpdates.shouldResumeInstall(SHA_A, rel, 14));
        assertFalse(AppUpdates.shouldResumeInstall(SHA_B, rel, 14));
        assertFalse(AppUpdates.shouldResumeInstall(SHA_A, rel, 15));
        assertFalse(AppUpdates.shouldResumeInstall(null, rel, 14));
        assertFalse(AppUpdates.shouldResumeInstall(SHA_A, null, 14));
    }

    @Test
    public void dialogMessagePrefersActiveStatusAndAppendsLastCheckedTimestamp() throws JSONException {
        UpdateRelease rel = makeRelease(18, "1.8.0", 9_100_000L, SHA_A);
        DateFormat utcFmt = new SimpleDateFormat("yyyy-MM-dd HH:mm", Locale.US);
        utcFmt.setTimeZone(TimeZone.getTimeZone("UTC"));
        long ts = 1_700_000_000_000L;
        String formatted = utcFmt.format(new Date(ts));

        assertEquals(
                "Downloading 1.8.0\u2026",
                AppUpdates.dialogMessage("Downloading 1.8.0\u2026", rel, 10, ts, utcFmt));
        assertEquals(
                "Version 1.8.0 available.\nLast checked " + formatted,
                AppUpdates.dialogMessage("", rel, 10, ts, utcFmt));
        assertEquals(
                "You're up to date.",
                AppUpdates.dialogMessage(null, rel, 18, 0L, utcFmt));
        assertEquals(
                "Check for a newer release.\nLast checked " + formatted,
                AppUpdates.dialogMessage(null, null, 18, ts, utcFmt));
    }

    @Test
    public void outcomeMessageCoversAllStateMachineBranches() throws JSONException {
        UpdateRelease rel = makeRelease(10, "1.0.0", 4_000_000L, SHA_A);
        assertEquals(
                "Couldn't check for updates. Try again when connected.",
                AppUpdates.outcomeMessage(true, rel, 1));
        assertEquals(
                "Check for a newer release.",
                AppUpdates.outcomeMessage(false, null, 10));
        assertEquals(
                "Version 1.0.0 available.",
                AppUpdates.outcomeMessage(false, rel, 9));
        assertEquals(
                "You're up to date.",
                AppUpdates.outcomeMessage(false, rel, 10));
    }
}
