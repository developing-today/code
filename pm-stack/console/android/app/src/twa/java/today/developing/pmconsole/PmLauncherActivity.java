package today.developing.pmconsole;

import android.content.pm.PackageInfo;
import android.content.pm.ShortcutManager;
import android.net.Uri;
import android.os.Build;
import android.util.Log;

import com.google.androidbrowserhelper.trusted.LauncherActivity;

/** Launches the TWA even when Android cannot fit the helper's optional site-settings shortcut. */
public class PmLauncherActivity extends LauncherActivity {
    private static final String TAG = "PmLauncherActivity";

    /** The page is told which build opened it, so More → This app can
     * show the installed version beside the newest available one and
     * say whether an update is waiting. Without this the web screen
     * cannot know what is installed, and the only version it could
     * show was the download's. */
    @Override
    protected Uri getLaunchingUrl() {
        Uri url = super.getLaunchingUrl();
        try {
            PackageInfo info = getPackageManager().getPackageInfo(getPackageName(), 0);
            return url.buildUpon()
                    .appendQueryParameter("appVersion", info.versionName)
                    .appendQueryParameter("appCode", String.valueOf(info.getLongVersionCode()))
                    .build();
        } catch (Exception e) {
            return url;
        }
    }

    @Override
    protected void launchTwa() {
        try {
            super.launchTwa();
        } catch (IllegalArgumentException failure) {
            if (!isSiteSettingsShortcutOverflow(failure)) {
                throw failure;
            }
            Log.w(TAG,
                    "Skipping the optional site-settings shortcut because the launcher is at capacity",
                    failure);
        }
    }

    private boolean isSiteSettingsShortcutOverflow(IllegalArgumentException failure) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.N_MR1) {
            return false;
        }
        ShortcutManager shortcuts = getSystemService(ShortcutManager.class);
        return shortcuts != null && ShortcutCapacity.shouldIgnoreSiteSettingsOverflow(
                failure,
                shortcuts.getMaxShortcutCountPerActivity(),
                shortcuts.getManifestShortcuts().size(),
                shortcuts.getDynamicShortcuts().size());
    }
}
