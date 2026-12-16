package today.developing.pmconsole;

import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import android.content.pm.ShortcutManager;

import com.google.androidbrowserhelper.trusted.ManageDataLauncherActivity;

import org.junit.Test;

public final class ShortcutCapacityTest {
    private static IllegalArgumentException siteSettingsCapacityFailure() {
        IllegalArgumentException failure = new IllegalArgumentException("shortcut limit");
        failure.setStackTrace(new StackTraceElement[] {
                new StackTraceElement(
                        ShortcutManager.class.getName(), "addDynamicShortcuts", null, 1),
                new StackTraceElement(
                        ManageDataLauncherActivity.class.getName(), "addSiteSettingsShortcut", null, 2),
                new StackTraceElement(
                        PmLauncherActivity.class.getName(), "launchTwa", null, 3)
        });
        return failure;
    }

    @Test
    public void fullStaticCapacitySuppressesOnlyTheSiteSettingsOverflow() {
        assertTrue(ShortcutCapacity.shouldIgnoreSiteSettingsOverflow(
                siteSettingsCapacityFailure(), 6, 6, 0));
    }

    @Test
    public void zeroShortcutCapacityIsTreatedAsFull() {
        assertTrue(ShortcutCapacity.shouldIgnoreSiteSettingsOverflow(
                siteSettingsCapacityFailure(), 0, 0, 0));
    }

    @Test
    public void spareCapacityDoesNotSuppressAnIllegalArgumentException() {
        assertFalse(ShortcutCapacity.shouldIgnoreSiteSettingsOverflow(
                siteSettingsCapacityFailure(), 7, 6, 0));
    }

    @Test
    public void unrelatedIllegalArgumentExceptionIsNotSuppressedAtCapacity() {
        IllegalArgumentException failure = new IllegalArgumentException("unrelated");
        failure.setStackTrace(new StackTraceElement[] {
                new StackTraceElement("some.other.Component", "run", null, 1)
        });

        assertFalse(ShortcutCapacity.shouldIgnoreSiteSettingsOverflow(failure, 6, 6, 0));
    }

    @Test
    public void unrecognizedShortcutManagerFailureIsNotSuppressedAtCapacity() {
        IllegalArgumentException failure = new IllegalArgumentException("shortcut limit");
        failure.setStackTrace(new StackTraceElement[] {
                new StackTraceElement(
                        ShortcutManager.class.getName(), "setDynamicShortcuts", null, 1),
                new StackTraceElement(
                        ManageDataLauncherActivity.class.getName(), "addSiteSettingsShortcut", null, 2)
        });

        assertFalse(ShortcutCapacity.shouldIgnoreSiteSettingsOverflow(failure, 6, 6, 0));
    }
}
