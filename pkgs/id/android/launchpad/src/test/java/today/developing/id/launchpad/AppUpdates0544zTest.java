package today.developing.id.launchpad;

import org.junit.Test;

import java.text.SimpleDateFormat;
import java.util.Date;
import java.util.Locale;
import java.util.TimeZone;

import static org.junit.Assert.*;

public class AppUpdates0544zTest {
    private static final String HASH_A = "a".repeat(64);
    private static final String HASH_B = "b".repeat(64);
    private static final String COMMIT_C = "c".repeat(40);

    private static UpdateRelease sampleRelease(int code, String version, int size, String hash) throws Exception {
        String json = "{"
                + "\"schema\":1,"
                + "\"package\":\"" + UpdateRelease.PACKAGE + "\","
                + "\"versionCode\":" + code + ","
                + "\"size\":" + size + ","
                + "\"versionName\":\"" + version + "\","
                + "\"sha256\":\"" + hash + "\","
                + "\"commit\":\"" + COMMIT_C + "\""
                + "}";
        return UpdateRelease.parse(json);
    }

    @Test
    public void availabilityBadgeLabelsAndDescriptionsTrackInstalledCode() throws Exception {
        UpdateRelease release = sampleRelease(42, "1.2.3", 5_200_000, HASH_A);

        assertFalse(AppUpdates.isUpdateAvailable(null, 10));
        assertFalse(AppUpdates.isUpdateAvailable(release, 42));
        assertFalse(AppUpdates.isUpdateAvailable(release, 50));
        assertTrue(AppUpdates.isUpdateAvailable(release, 41));

        assertEquals("Updates", AppUpdates.badgeLabel(release, 42));
        assertEquals("\u2191 Update", AppUpdates.badgeLabel(release, 41));
        assertEquals("App updates", AppUpdates.badgeDescription(release, 42));
        assertEquals("Update Launchpad to 1.2.3", AppUpdates.badgeDescription(release, 41));
    }

    @Test
    public void actionLabelAndInstalledCaptionHandleNullAndLocales() throws Exception {
        UpdateRelease release = sampleRelease(42, "1.2.3", 5_200_000, HASH_A);

        assertEquals("", AppUpdates.actionLabel(null, false, Locale.US));
        assertEquals("Install 1.2.3", AppUpdates.actionLabel(release, true, Locale.US));
        assertEquals("Download 1.2.3  \u00b7  5.2 MB", AppUpdates.actionLabel(release, false, Locale.US));
        assertEquals("Download 1.2.3  \u00b7  5,2 MB", AppUpdates.actionLabel(release, false, Locale.FRANCE));

        assertEquals("Installed  \u00b7  ID Launchpad 1.2.0", AppUpdates.installedCaption("1.2.0"));
        assertEquals("Installed  \u00b7  ID Launchpad ", AppUpdates.installedCaption(null));
    }

    @Test
    public void shouldResumeInstallRequiresMatchingHashAndNewerCode() throws Exception {
        UpdateRelease release = sampleRelease(42, "1.2.3", 5_200_000, HASH_A);

        assertTrue(AppUpdates.shouldResumeInstall(HASH_A, release, 41));
        assertFalse(AppUpdates.shouldResumeInstall(HASH_B, release, 41));
        assertFalse(AppUpdates.shouldResumeInstall(null, release, 41));
        assertFalse(AppUpdates.shouldResumeInstall(HASH_A, null, 41));
        assertFalse(AppUpdates.shouldResumeInstall(HASH_A, release, 42));
    }

    @Test
    public void outcomeAndDialogMessageCoverStatusOverrideAndTimestampFormatting() throws Exception {
        UpdateRelease release = sampleRelease(42, "1.2.3", 5_200_000, HASH_A);

        assertEquals("Couldn't check for updates. Try again when connected.",
                AppUpdates.outcomeMessage(true, release, 10));
        assertEquals("Check for a newer release.",
                AppUpdates.outcomeMessage(false, null, 10));
        assertEquals("Version 1.2.3 available.",
                AppUpdates.outcomeMessage(false, release, 41));
        assertEquals("You're up to date.",
                AppUpdates.outcomeMessage(false, release, 42));

        assertEquals("Downloading 1.2.3...",
                AppUpdates.dialogMessage("Downloading 1.2.3...", release, 41, 1_700_000_000_000L, null));
        assertEquals("Version 1.2.3 available.",
                AppUpdates.dialogMessage("", release, 41, 0L, null));

        SimpleDateFormat utc = new SimpleDateFormat("yyyy-MM-dd HH:mm", Locale.US);
        utc.setTimeZone(TimeZone.getTimeZone("UTC"));
        long ts = 1_700_000_000_000L;
        String formatted = utc.format(new Date(ts));
        assertEquals("You're up to date.\nLast checked " + formatted,
                AppUpdates.dialogMessage(null, release, 42, ts, utc));
    }
}
