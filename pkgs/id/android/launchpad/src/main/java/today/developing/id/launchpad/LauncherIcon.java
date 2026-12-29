package today.developing.id.launchpad;

import android.content.ComponentName;
import android.content.Context;
import android.content.pm.PackageManager;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Keeps the launcher icon in step with the {@link MarkColor} setting.
 *
 * The manifest declares one activity-alias per colorway
 * ({@code .LaunchpadIcon<Color>}), each targeting
 * {@code .LaunchpadActivity} and carrying that colorway's adaptive icon
 * ({@code @mipmap/launchpad_icon_<color>}). The green alias is the
 * manifest-default enabled one; the other seven start disabled. Applying
 * a selection enables exactly the chosen alias and disables the rest, so
 * exactly one launcher entry exists at all times. Applying runs on every
 * mark color change and on launch, which heals any drift between the
 * stored preference and the component states.
 *
 * <p>The desired end state is computed by {@link #desiredStates} as a
 * pure plan so the mapping is testable off-device; {@link #apply} only
 * executes the plan against the {@link PackageManager}, skipping
 * components already in their desired state.
 */
final class LauncherIcon {
    /** Alias class names are {@code <package>.LaunchpadIcon<Color>}. */
    static final String CLASS_PREFIX = "today.developing.id.launchpad.LaunchpadIcon";

    private LauncherIcon() {}

    /** Launcher component class name for a colorway key. */
    static String componentClassName(String color) {
        if (!MarkColor.isValid(color)) return null;
        return CLASS_PREFIX + Character.toUpperCase(color.charAt(0)) + color.substring(1);
    }

    /** Launcher component class name for a colorway. */
    static String componentClassName(MarkColor markColor) {
        return markColor == null ? null : componentClassName(markColor.color);
    }

    /** All eight launcher components, in {@link MarkColor#ALL} order. */
    static List<String> allComponents() {
        List<String> components = new ArrayList<>(MarkColor.ALL.size());
        for (String color : MarkColor.ALL) {
            components.add(componentClassName(color));
        }
        return List.copyOf(components);
    }

    /**
     * The manifest-declared default state: the green alias starts
     * enabled, the other seven start disabled.
     */
    static boolean manifestDefaultEnabled(String componentClassName) {
        return componentClassName(MarkColor.GREEN).equals(componentClassName);
    }

    /**
     * The plan a selection asks for: exactly the selected colorway's
     * component enabled, the other seven disabled. A null selection is
     * the green default, matching {@link MarkColor#decodeOrDefault}.
     */
    static Map<String, Boolean> desiredStates(MarkColor selected) {
        String chosen = componentClassName(selected != null ? selected : MarkColor.DEFAULT);
        Map<String, Boolean> states = new LinkedHashMap<>();
        for (String component : allComponents()) {
            states.put(component, component.equals(chosen));
        }
        return states;
    }

    /**
     * Executes the plan for {@code selected}: enables the chosen alias
     * first (so a launcher entry exists throughout the switch), then
     * disables the others, with {@code DONT_KILL_APP} so the running
     * app is not restarted. Components already in their desired state
     * are left untouched, so re-applying an unchanged selection is a
     * no-op. Whether a launcher redraws the icon immediately or on its
     * own cadence after the switch is a property of the launcher, not
     * of this setting.
     */
    static void apply(Context context, MarkColor selected) {
        if (context == null) return;
        Context app = context.getApplicationContext();
        Context ctx = app != null ? app : context;
        PackageManager pm = ctx.getPackageManager();
        if (pm == null) return;
        String pkg = ctx.getPackageName();
        Map<String, Boolean> plan = desiredStates(selected);
        // Enable the chosen component before disabling any other, so
        // exactly one launcher entry is enabled at every step.
        for (Map.Entry<String, Boolean> entry : plan.entrySet()) {
            if (entry.getValue()) setEnabled(pm, pkg, entry.getKey(), true);
        }
        for (Map.Entry<String, Boolean> entry : plan.entrySet()) {
            if (!entry.getValue()) setEnabled(pm, pkg, entry.getKey(), false);
        }
    }

    /** Re-applies the stored selection (green default) — the launch heal. */
    static void applyStored(Context context) {
        apply(context, MarkColor.load(context));
    }

    private static void setEnabled(PackageManager pm, String pkg, String className, boolean enable) {
        ComponentName component = new ComponentName(pkg, className);
        int current = pm.getComponentEnabledSetting(component);
        boolean effective = current == PackageManager.COMPONENT_ENABLED_STATE_ENABLED
                || (current == PackageManager.COMPONENT_ENABLED_STATE_DEFAULT
                    && manifestDefaultEnabled(className));
        if (effective == enable) return;
        pm.setComponentEnabledSetting(
                component,
                enable ? PackageManager.COMPONENT_ENABLED_STATE_ENABLED
                        : PackageManager.COMPONENT_ENABLED_STATE_DISABLED,
                PackageManager.DONT_KILL_APP);
    }
}
