package today.developing.pmconsole;

import android.content.ComponentName;
import android.content.Context;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;

/** The mark's color: eight colorways, amber (orange) by default, as in iD.
 * The launcher icon follows the choice through one activity-alias per
 * colorway; exactly the chosen alias is enabled. */
public final class MarkColor {
    public static final String[] COLORS = {
        "orange", "green", "cyan", "purple", "red", "yellow", "pink", "white"
    };
    public static final String DEFAULT = "orange";
    private static final String PREFS = "pm_mark_color";
    private static final String KEY = "pm.mark-color.v1";

    private MarkColor() {}

    public static boolean isValid(String color) {
        if (color == null) return false;
        for (String c : COLORS) if (c.equals(color)) return true;
        return false;
    }

    public static String stored(Context context) {
        SharedPreferences prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        String color = prefs.getString(KEY, DEFAULT);
        return isValid(color) ? color : DEFAULT;
    }

    public static void store(Context context, String color) {
        if (!isValid(color)) return;
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
                .edit().putString(KEY, color).apply();
        apply(context, color);
    }

    static String aliasClass(String color) {
        String cap = Character.toUpperCase(color.charAt(0)) + color.substring(1);
        return "today.developing.pmconsole.PmIcon" + cap;
    }

    /** Enable exactly the chosen alias (chosen first, so the launcher
     * never sees zero). Runs on change and on launch (drift heal). */
    public static void apply(Context context, String color) {
        if (!isValid(color)) color = DEFAULT;
        PackageManager pm = context.getPackageManager();
        String pkg = context.getPackageName();
        pm.setComponentEnabledSetting(
                new ComponentName(pkg, aliasClass(color)),
                PackageManager.COMPONENT_ENABLED_STATE_ENABLED,
                PackageManager.DONT_KILL_APP);
        for (String c : COLORS) {
            if (!c.equals(color)) {
                pm.setComponentEnabledSetting(
                        new ComponentName(pkg, aliasClass(c)),
                        PackageManager.COMPONENT_ENABLED_STATE_DISABLED,
                        PackageManager.DONT_KILL_APP);
            }
        }
    }

    public static void heal(Context context) {
        apply(context, stored(context));
    }
}
