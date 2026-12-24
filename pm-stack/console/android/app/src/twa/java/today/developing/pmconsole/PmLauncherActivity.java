package today.developing.pmconsole;

import android.content.pm.ShortcutManager;
import android.os.Build;
import android.util.Log;

import com.google.androidbrowserhelper.trusted.LauncherActivity;

/** Launches the TWA even when Android cannot fit the helper's optional site-settings shortcut. */
public class PmLauncherActivity extends LauncherActivity {
    private static final String TAG = "PmLauncherActivity";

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
