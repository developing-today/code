package today.developing.id.launchpad;

import org.junit.Test;

import java.text.SimpleDateFormat;
import java.util.Locale;
import java.util.TimeZone;

import static org.junit.Assert.*;

/**
 * Unit tests for {@link AppUpdates} pure JVM state-machine helpers:
 * update availability, badge/action copy, permission-return resumption,
 * and dialog status precedence.
 */
public final class AppUpdates2035zTest {
    private static final String HASH_A =
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    private static final String HASH_B =
            "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
    private static final String COMMIT_A =
            "1111111111111111111111111111111111111111";

    private static UpdateRelease sampleRelease(int versionCode, String versionName, int sizeBytes, String sha256)
            throws Exception {
        String json = "{"
                + "\"schema\":1,"
                + "\"package\":\"" + UpdateRelease.PACKAGE + "\","
                + "\"versionCode\":" + versionCode + ","
                + "\"versionName\":\"" + versionName + "\","
                + "\"size\":" + sizeBytes + ","
                + "\"sha256\":\"" + sha256 + "\","
                + "\"commit\":\"" + COMMIT_A + "\""
                + "}";
        return UpdateRelease.parse(json);
    }

    @Test
    public void availabilityAndBadgeLabelsDistinguishNewerEqualAndMissingReleases() throws Exception {
        UpdateRelease release = sampleRelease(42, "1.4.2", 14_500_000, HASH_A);

        assertFalse(AppUpdates.isUpdateAvailable(null, 41));
        assertFalse(AppUpdates.isUpdateAvailable(release, 42));
        assertFalse(AppUpdates.isUpdateAvailable(release, 43));
        assertTrue(AppUpdates.isUpdateAvailable(release, 41));

        assertEquals("↑ Update", AppUpdates.badgeLabel(release, 41));
        assertEquals("Updates", AppUpdates.badgeLabel(release, 42));
        assertEquals("Updates", AppUpdates.badgeLabel(null, 1));

        assertEquals("Update Launchpad to 1.4.2", AppUpdates.badgeDescription(release, 41));
        assertEquals("App updates", AppUpdates.badgeDescription(release, 42));
    }

    @Test
    public void actionLabelAndInstalledCaptionFormatDeterministically() throws Exception {
        UpdateRelease release = sampleRelease(42, "2.1.0", 12_340_000, HASH_A);

        assertEquals("", AppUpdates.actionLabel(null, false, Locale.US));
        assertEquals("Install 2.1.0", AppUpdates.actionLabel(release, true, Locale.US));
        assertEquals("Download 2.1.0  ·  12.3 MB", AppUpdates.actionLabel(release, false, Locale.US));

        assertEquals("Installed  ·  ID Launchpad 2.0.5", AppUpdates.installedCaption("2.0.5"));
        assertEquals("Installed  ·  ID Launchpad ", AppUpdates.installedCaption(null));
    }

    @Test
    public void shouldResumeInstallRequiresMatchingHashAndNewerVersionCode() throws Exception {
        UpdateRelease release = sampleRelease(50, "3.0.0", 9_000_000, HASH_A);

        assertTrue(AppUpdates.shouldResumeInstall(HASH_A, release, 49));
        assertFalse(AppUpdates.shouldResumeInstall(null, release, 49));
        assertFalse(AppUpdates.shouldResumeInstall(HASH_B, release, 49));
        assertFalse(AppUpdates.shouldResumeInstall(HASH_A, release, 50));
        assertFalse(AppUpdates.shouldResumeInstall(HASH_A, null, 49));
    }

    @Test
    public void outcomeAndDialogMessageRespectFailureAndActiveStatusPrecedence() throws Exception {
        UpdateRelease release = sampleRelease(60, "3.2.1", 8_500_000, HASH_A);

        assertEquals(
                "Couldn't check for updates. Try again when connected.",
                AppUpdates.outcomeMessage(true, release, 59));
        assertEquals(
                "Check for a newer release.",
                AppUpdates.outcomeMessage(false, null, 59));
        assertEquals(
                "Version 3.2.1 available.",
                AppUpdates.outcomeMessage(false, release, 59));
        assertEquals(
                "You're up to date.",
                AppUpdates.outcomeMessage(false, release, 60));

        SimpleDateFormat fmt = new SimpleDateFormat("yyyy-MM-dd HH:mm", Locale.US);
        fmt.setTimeZone(TimeZone.getTimeZone("UTC"));

        // Active status overrides cached outcome and timestamp.
        assertEquals(
                "Downloading 3.2.1…",
                AppUpdates.dialogMessage("Downloading 3.2.1…", release, 59, 1_700_000_000_000L, fmt));

        // Empty status falls back to outcome + formatted timestamp when lastSuccessMs > 0.
        String withTimestamp = AppUpdates.dialogMessage("", release, 59, 0L, fmt);
        assertEquals("Version 3.2.1 available.", withTimestamp);

        String withChecked = AppUpdates.dialogMessage(null, release, 60, 1_700_000_000_000L, fmt);
        assertEquals("You're up to date.\nLast checked 2023-11-14 22:13", withChecked);
    }
}
