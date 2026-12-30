package today.developing.id.launchpad;

import org.json.JSONException;
import org.json.JSONObject;
import java.text.DateFormat;
import java.text.SimpleDateFormat;
import java.util.Locale;
import java.util.TimeZone;
import org.junit.Test;

import static org.junit.Assert.*;

/** Oracles for #26011: every branch of the AppUpdates check state machine —
 * up to date, update available, check failed, and malformed release — maps
 * to exactly one user-facing message. Release fixtures follow the same
 * channel schema as UpdateReleaseTest. */
public final class AppUpdatesTest {
    private static final String SHA = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    private UpdateRelease release(int code) throws JSONException {
        return UpdateRelease.parse(new JSONObject().put("schema", 1)
                .put("package", "today.developing.id.launchpad").put("versionCode", code)
                .put("versionName", "0.7.0").put("size", 3).put("sha256", SHA)
                .put("commit", "4c9a581113be6f0e411f089311bd353cc3147508").toString());
    }

    @Test public void updateAvailableNamesTheNewVersion() throws JSONException {
        assertEquals("Version 0.7.0 available.", AppUpdates.outcomeMessage(false, release(7), 6));
    }

    @Test public void upToDateCoversEqualAndOlderReleases() throws JSONException {
        assertEquals("You're up to date.", AppUpdates.outcomeMessage(false, release(7), 7));
        assertEquals("You're up to date.", AppUpdates.outcomeMessage(false, release(6), 7));
        // Invariant: the message flips exactly at the installed-code boundary.
        for (int code = 1; code <= 12; code++) {
            String expected = code > 7 ? "Version 0.7.0 available." : "You're up to date.";
            assertEquals(expected, AppUpdates.outcomeMessage(false, release(code), 7));
        }
    }

    @Test public void failedCheckOutranksAnyCachedRelease() throws JSONException {
        String failed = "Couldn't check for updates. Try again when connected.";
        assertEquals(failed, AppUpdates.outcomeMessage(true, release(99), 1));
        assertEquals(failed, AppUpdates.outcomeMessage(true, null, 0));
    }

    @Test public void malformedReleaseLandsOnTheNoReleaseBranch() {
        assertEquals("Check for a newer release.", AppUpdates.outcomeMessage(false, null, 7));
        for (String bad : new String[]{"", "not json", "{}", "{\"schema\":2}"}) {
            assertThrows(JSONException.class, () -> UpdateRelease.parse(bad));
        }
        assertThrows(JSONException.class, () -> UpdateRelease.parse(null));
    }

    @Test public void badgeHelpersMirrorUpdateAvailabilityBoundary() throws JSONException {
        UpdateRelease rel = release(7);
        assertTrue(AppUpdates.isUpdateAvailable(rel, 6));
        assertFalse(AppUpdates.isUpdateAvailable(rel, 7));
        assertFalse(AppUpdates.isUpdateAvailable(null, 0));

        assertEquals("↑ Update", AppUpdates.badgeLabel(rel, 6));
        assertEquals("Updates", AppUpdates.badgeLabel(rel, 7));
        assertEquals("Updates", AppUpdates.badgeLabel(null, 0));

        assertEquals("Update Launchpad to 0.7.0", AppUpdates.badgeDescription(rel, 6));
        assertEquals("App updates", AppUpdates.badgeDescription(rel, 7));
        assertEquals("App updates", AppUpdates.badgeDescription(null, 0));
    }

    @Test public void actionLabelCoversCachedUncachedAndNullReleases() throws JSONException {
        UpdateRelease r = UpdateRelease.parse(new JSONObject().put("schema", 1)
                .put("package", "today.developing.id.launchpad").put("versionCode", 8)
                .put("versionName", "0.8.0").put("size", 2_500_000).put("sha256", SHA)
                .put("commit", "4c9a581113be6f0e411f089311bd353cc3147508").toString());
        assertEquals("Install 0.8.0", AppUpdates.actionLabel(r, true, Locale.US));
        assertEquals("Download 0.8.0  ·  2.5 MB", AppUpdates.actionLabel(r, false, Locale.US));
        assertEquals("", AppUpdates.actionLabel(null, false, Locale.US));
    }

    @Test public void installedCaptionFormatsVersionAndGuardsNull() {
        assertEquals("Installed  ·  ID Launchpad 0.7.0", AppUpdates.installedCaption("0.7.0"));
        assertEquals("Installed  ·  ID Launchpad ", AppUpdates.installedCaption(null));
    }

    @Test public void shouldResumeInstallRequiresMatchingHashAndNewerRelease() throws JSONException {
        UpdateRelease rel = release(8);
        assertTrue(AppUpdates.shouldResumeInstall(SHA, rel, 7));
        assertFalse(AppUpdates.shouldResumeInstall(SHA, rel, 8));
        assertFalse(AppUpdates.shouldResumeInstall("0000", rel, 7));
        assertFalse(AppUpdates.shouldResumeInstall(null, rel, 7));
        assertFalse(AppUpdates.shouldResumeInstall(SHA, null, 7));
    }

    @Test public void dialogMessageCoversStatusOverrideAndTimestampFormatting() throws JSONException {
        UpdateRelease rel = release(8);
        DateFormat utc = new SimpleDateFormat("yyyy-MM-dd HH:mm", Locale.US);
        utc.setTimeZone(TimeZone.getTimeZone("UTC"));

        assertEquals(
                "Checking GitHub for updates…",
                AppUpdates.dialogMessage("Checking GitHub for updates…", rel, 7, 1_700_000_000_000L, utc));
        assertEquals(
                "Version 0.7.0 available.",
                AppUpdates.dialogMessage("", rel, 7, 0L, utc));
        assertEquals(
                "Version 0.7.0 available.\nLast checked 2023-11-14 22:13",
                AppUpdates.dialogMessage(null, rel, 7, 1_700_000_000_000L, utc));
        assertEquals(
                "You're up to date.\nLast checked 2023-11-14 22:13",
                AppUpdates.dialogMessage("", rel, 8, 1_700_000_000_000L, utc));
    }
}
