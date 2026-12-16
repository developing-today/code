package today.developing.pmconsole;

import android.content.pm.ShortcutManager;

import com.google.androidbrowserhelper.trusted.ManageDataLauncherActivity;

/** Recognizes only the helper's dynamic site-settings shortcut-capacity failure. */
final class ShortcutCapacity {
    private ShortcutCapacity() {}

    static boolean shouldIgnoreSiteSettingsOverflow(
            IllegalArgumentException failure,
            int maxShortcuts,
            int manifestShortcutCount,
            int dynamicShortcutCount) {
        if (failure == null
                || maxShortcuts <= 0
                || manifestShortcutCount + dynamicShortcutCount < maxShortcuts) {
            return false;
        }

        boolean addingDynamicShortcut = false;
        boolean fromSiteSettingsHelper = false;
        for (StackTraceElement frame : failure.getStackTrace()) {
            if (ShortcutManager.class.getName().equals(frame.getClassName())
                    && "addDynamicShortcuts".equals(frame.getMethodName())) {
                addingDynamicShortcut = true;
            }
            if (ManageDataLauncherActivity.class.getName().equals(frame.getClassName())
                    && "addSiteSettingsShortcut".equals(frame.getMethodName())) {
                fromSiteSettingsHelper = true;
            }
        }
        return addingDynamicShortcut && fromSiteSettingsHelper;
    }
}
