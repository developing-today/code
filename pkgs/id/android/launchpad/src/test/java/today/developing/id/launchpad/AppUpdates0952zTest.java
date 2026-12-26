package today.developing.id.launchpad;

import org.json.JSONException;
import org.json.JSONObject;
import org.junit.Test;

import java.text.DateFormat;
import java.text.SimpleDateFormat;
import java.util.Locale;
import java.util.TimeZone;

import static org.junit.Assert.*;

/** Edge-case tests for AppUpdates pure formatting, timestamp composition, and install-resume guards. */
public final class AppUpdates0952zTest {
    private static final String SHA =
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    private static final String COMMIT = "4c9a581113be6f0e411f089311bd353cc3147508";

    private static UpdateRelease makeRelease(int code, String version, int size) throws JSONException {
        return UpdateRelease.parse(new JSONObject()
                .put("schema", 1)
                .put("package", UpdateRelease.PACKAGE)
                .put("versionCode", code)
                .put("versionName", version)
                .put("size", size)
                .put("sha256", SHA)
                .put("commit", COMMIT)
                .toString());
    }

    @Test
    public void dialogMessagePrioritizesActiveStatusOverCachedOutcomeAndTimestamp() throws JSONException {
        UpdateRelease newer = makeRelease(10, "1.2.3", 4_200_000);
        DateFormat utc = new SimpleDateFormat("yyyy-MM-dd HH:mm", Locale.US);
        utc.setTimeZone(TimeZone.getTimeZone("UTC"));

        String active = AppUpdates.dialogMessage("Downloading 1.2.3…", newer, 9, 1_700_000_000_000L, utc);
        assertEquals("Downloading 1.2.3…", active);
    }

    @Test
    public void dialogMessageAppendsLastCheckedOnlyForPositiveTimestamps() throws JSONException {
        UpdateRelease current = makeRelease(10, "1.2.3", 4_200_000);
        DateFormat utc = new SimpleDateFormat("yyyy-MM-dd HH:mm", Locale.US);
        utc.setTimeZone(TimeZone.getTimeZone("UTC"));

        assertEquals("You're up to date.", AppUpdates.dialogMessage("", current, 10, 0L, utc));
        assertEquals("You're up to date.", AppUpdates.dialogMessage(null, current, 10, -500L, utc));

        String withTime = AppUpdates.dialogMessage(null, current, 10, 1_700_000_000_000L, utc);
        assertEquals("You're up to date.\nLast checked 2023-11-14 22:13", withTime);

        String availableWithTime = AppUpdates.dialogMessage("", current, 9, 1_700_000_000_000L, utc);
        assertEquals("Version 1.2.3 available.\nLast checked 2023-11-14 22:13", availableWithTime);

        String noReleaseWithTime = AppUpdates.dialogMessage(null, null, 9, 1_700_000_000_000L, utc);
        assertEquals("Check for a newer release.\nLast checked 2023-11-14 22:13", noReleaseWithTime);
    }

    @Test
    public void actionLabelHonorsLocaleFormattingAndCachedState() throws JSONException {
        UpdateRelease release = makeRelease(12, "2.0.1", 12_340_000);
        assertEquals("Install 2.0.1", AppUpdates.actionLabel(release, true, Locale.US));
        assertEquals("Install 2.0.1", AppUpdates.actionLabel(release, true, Locale.FRANCE));
        assertEquals("Download 2.0.1  ·  12.3 MB", AppUpdates.actionLabel(release, false, Locale.US));
        assertEquals("Download 2.0.1  ·  12,3 MB", AppUpdates.actionLabel(release, false, Locale.FRANCE));
        assertEquals("", AppUpdates.actionLabel(null, true, null));
    }

    @Test
    public void shouldResumeInstallEnforcesExactHashAndNewerVersion() throws JSONException {
        UpdateRelease release = makeRelease(15, "2.1.0", 3_000_000);
        assertTrue(AppUpdates.shouldResumeInstall(SHA, release, 14));
        assertFalse(AppUpdates.shouldResumeInstall(SHA.toUpperCase(Locale.ROOT), release, 14));
        assertFalse(AppUpdates.shouldResumeInstall(SHA, release, 15));
        assertFalse(AppUpdates.shouldResumeInstall(SHA, release, Long.MAX_VALUE));
        assertFalse(AppUpdates.shouldResumeInstall(SHA, null, 0));
        assertFalse(AppUpdates.shouldResumeInstall("", release, 14));
    }

    @Test
    public void availabilityAndCaptionsHandleBoundaryInstalledCodes() throws JSONException {
        UpdateRelease release = makeRelease(1, "0.0.1", 1_000_000);
        assertTrue(AppUpdates.isUpdateAvailable(release, 0));
        assertTrue(AppUpdates.isUpdateAvailable(release, -1));
        assertFalse(AppUpdates.isUpdateAvailable(release, 1));
        assertFalse(AppUpdates.isUpdateAvailable(release, Long.MAX_VALUE));

        assertEquals("Installed  ·  ID Launchpad ", AppUpdates.installedCaption(""));
        assertEquals("Installed  ·  ID Launchpad 0.0.1", AppUpdates.installedCaption("0.0.1"));
        assertEquals("↑ Update", AppUpdates.badgeLabel(release, 0));
        assertEquals("Update Launchpad to 0.0.1", AppUpdates.badgeDescription(release, 0));
    }
}
