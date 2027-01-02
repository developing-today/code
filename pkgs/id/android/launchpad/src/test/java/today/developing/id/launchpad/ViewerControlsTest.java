package today.developing.id.launchpad;

import android.content.SharedPreferences;
import android.view.View;

import org.json.JSONObject;
import org.junit.Test;

import java.util.HashMap;
import java.util.Map;
import java.util.Set;

import static org.junit.Assert.*;

/** Oracle for #25996: a recreated player's saved fullscreen flag, not the
 * start-full preference, decides the restored immersive state. */
public class ViewerControlsTest {
    /** Pure-JVM in-memory SharedPreferences for testing persistence helpers without Android runtime. */
    static final class MemoryPrefs implements SharedPreferences {
        private final Map<String, Object> map = new HashMap<>();

        @Override public Map<String, ?> getAll() { return new HashMap<>(map); }
        @Override public String getString(String key, String defValue) {
            Object v = map.get(key);
            return v instanceof String ? (String) v : defValue;
        }
        @SuppressWarnings("unchecked")
        @Override public Set<String> getStringSet(String key, Set<String> defValues) {
            Object v = map.get(key);
            return v instanceof Set ? (Set<String>) v : defValues;
        }
        @Override public int getInt(String key, int defValue) {
            Object v = map.get(key);
            return v instanceof Integer ? (Integer) v : defValue;
        }
        @Override public long getLong(String key, long defValue) {
            Object v = map.get(key);
            return v instanceof Long ? (Long) v : defValue;
        }
        @Override public float getFloat(String key, float defValue) {
            Object v = map.get(key);
            return v instanceof Float ? (Float) v : defValue;
        }
        @Override public boolean getBoolean(String key, boolean defValue) {
            Object v = map.get(key);
            return v instanceof Boolean ? (Boolean) v : defValue;
        }
        @Override public boolean contains(String key) { return map.containsKey(key); }
        @Override public void registerOnSharedPreferenceChangeListener(OnSharedPreferenceChangeListener l) {}
        @Override public void unregisterOnSharedPreferenceChangeListener(OnSharedPreferenceChangeListener l) {}
        @Override public Editor edit() {
            return new Editor() {
                private final Map<String, Object> staged = new HashMap<>();
                private boolean cleared;
                @Override public Editor putString(String k, String v) { staged.put(k, v); return this; }
                @Override public Editor putStringSet(String k, Set<String> v) { staged.put(k, v); return this; }
                @Override public Editor putInt(String k, int v) { staged.put(k, v); return this; }
                @Override public Editor putLong(String k, long v) { staged.put(k, v); return this; }
                @Override public Editor putFloat(String k, float v) { staged.put(k, v); return this; }
                @Override public Editor putBoolean(String k, boolean v) { staged.put(k, v); return this; }
                @Override public Editor remove(String k) { staged.put(k, null); return this; }
                @Override public Editor clear() { cleared = true; return this; }
                @Override public boolean commit() { apply(); return true; }
                @Override public void apply() {
                    if (cleared) map.clear();
                    for (Map.Entry<String, Object> e : staged.entrySet()) {
                        if (e.getValue() == null) map.remove(e.getKey());
                        else map.put(e.getKey(), e.getValue());
                    }
                }
            };
        }
    }

    @Test public void savedFullscreenRestoresImmersiveEvenWithoutThePreference() {
        assertTrue(ViewerControls.initialFull(Boolean.TRUE, false));
    }

    @Test public void savedWindowedRestoresChromeEvenWithThePreference() {
        assertFalse(ViewerControls.initialFull(Boolean.FALSE, true));
    }

    @Test public void noSavedStateFallsBackToThePreference() {
        assertTrue(ViewerControls.initialFull(null, true));
        assertFalse(ViewerControls.initialFull(null, false));
    }

    @Test public void textScaleAndZoomClampCorruptedPreferences() {
        assertEquals(85, ViewerControls.clampTextScale(-100));
        assertEquals(85, ViewerControls.clampTextScale(0));
        assertEquals(100, ViewerControls.clampTextScale(100));
        assertEquals(150, ViewerControls.clampTextScale(400));

        assertEquals(100, ViewerControls.textZoom(100, 100));
        assertEquals(85, ViewerControls.textZoom(100, 10));
        assertEquals(150, ViewerControls.textZoom(100, 999));
        assertEquals(1, ViewerControls.textZoom(0, 85));
    }

    @Test public void safePaddingAppliesImeOnlyInFullscreenAndClampsNegativeInsets() {
        assertArrayEquals(new int[]{4, 6, 8, 250},
                ViewerControls.safePadding(4, 6, 8, 10, 16, 24, 12, 240, true));
        assertArrayEquals(new int[]{20, 30, 20, 250},
                ViewerControls.safePadding(4, 6, 8, 10, 16, 24, 12, 240, false));
        assertArrayEquals(new int[]{4, 6, 8, 10},
                ViewerControls.safePadding(4, 6, 8, 10, -5, -10, -3, -20, false));
    }

    @Test public void textScaleProgressRoundTripsAndClampsBounds() {
        assertEquals(0, ViewerControls.textScaleProgress(0));
        assertEquals(0, ViewerControls.textScaleProgress(ViewerControls.MIN_TEXT_SCALE));
        assertEquals(3, ViewerControls.textScaleProgress(ViewerControls.DEFAULT_TEXT_SCALE));
        assertEquals(ViewerControls.TEXT_SCALE_MAX_PROGRESS,
                ViewerControls.textScaleProgress(ViewerControls.MAX_TEXT_SCALE));
        assertEquals(ViewerControls.TEXT_SCALE_MAX_PROGRESS, ViewerControls.textScaleProgress(999));

        assertEquals(ViewerControls.MIN_TEXT_SCALE, ViewerControls.progressToTextScale(-5));
        assertEquals(ViewerControls.MIN_TEXT_SCALE, ViewerControls.progressToTextScale(0));
        assertEquals(ViewerControls.DEFAULT_TEXT_SCALE, ViewerControls.progressToTextScale(3));
        assertEquals(ViewerControls.MAX_TEXT_SCALE,
                ViewerControls.progressToTextScale(ViewerControls.TEXT_SCALE_MAX_PROGRESS));
        assertEquals(ViewerControls.MAX_TEXT_SCALE, ViewerControls.progressToTextScale(99));

        for (int step = 0; step <= ViewerControls.TEXT_SCALE_MAX_PROGRESS; step++) {
            int scale = ViewerControls.progressToTextScale(step);
            assertEquals(step, ViewerControls.textScaleProgress(scale));
        }
    }

    @Test public void layoutPrefsClampingDefaultsRoundTripAndWebJsonSchemaParity() throws Exception {
        MemoryPrefs prefs = new MemoryPrefs();
        ViewerControls.LayoutPrefs defaults = ViewerControls.LayoutPrefs.load(prefs);
        assertTrue(defaults.sidebarOpen);
        assertEquals(ViewerControls.DOCK_BOTTOM, defaults.controlDock);
        assertEquals(ViewerControls.DEFAULT_CONTROL_SCALE, defaults.controlScale);
        assertFalse(defaults.leftHanded);
        assertFalse(defaults.compactMode);

        // Null prefs safely returns defaults.
        assertEquals(defaults, ViewerControls.LayoutPrefs.load(null));

        // Clamping & normalization.
        ViewerControls.LayoutPrefs clamped = new ViewerControls.LayoutPrefs(false, "invalid", 999, true, true);
        assertEquals(ViewerControls.DOCK_BOTTOM, clamped.controlDock);
        assertEquals(ViewerControls.MAX_CONTROL_SCALE, clamped.controlScale);
        ViewerControls.LayoutPrefs low = new ViewerControls.LayoutPrefs(true, ViewerControls.DOCK_TOP, 10, false, false);
        assertEquals(ViewerControls.DOCK_TOP, low.controlDock);
        assertEquals(ViewerControls.MIN_CONTROL_SCALE, low.controlScale);

        // Save/load round-trip.
        ViewerControls.LayoutPrefs custom = new ViewerControls.LayoutPrefs(false, ViewerControls.DOCK_TOP, 125, true, true);
        custom.save(prefs);
        assertEquals(ViewerControls.LAYOUT_SCHEMA, prefs.getString("layoutSchema", ""));
        assertEquals(custom, ViewerControls.LayoutPrefs.load(prefs));

        // toWebJson() matches web id.ui-layout.v1 schema.
        JSONObject webJson = new JSONObject(custom.toWebJson());
        assertEquals(1, webJson.getInt("version"));
        assertTrue(webJson.getBoolean("sidebarCollapsed"));
        assertEquals("top", webJson.getString("controlDock"));
        assertEquals(1.25, webJson.getDouble("controlScale"), 0.0001);
        assertTrue(webJson.getBoolean("leftHanded"));
        assertTrue(webJson.getBoolean("compactMode"));

        JSONObject defaultWebJson = new JSONObject(defaults.toWebJson());
        assertEquals(1, defaultWebJson.getInt("version"));
        assertFalse(defaultWebJson.getBoolean("sidebarCollapsed"));
        assertEquals("bottom", defaultWebJson.getString("controlDock"));
        assertEquals(1.0, defaultWebJson.getDouble("controlScale"), 0.0001);
        assertFalse(defaultWebJson.getBoolean("leftHanded"));
        assertFalse(defaultWebJson.getBoolean("compactMode"));

        String script = ViewerControls.layoutSyncScript(custom);
        assertTrue(script.contains(ViewerControls.LAYOUT_SCHEMA));
        assertTrue(script.contains("localStorage.setItem"));
        assertTrue(script.contains("id-layout-prefs"));
        assertTrue(script.contains("\"controlDock\":\"top\""));
    }

    @Test public void applyLayoutHelpersComputeDockScaleDirectionAndCompactDimensions() {
        assertEquals(0, ViewerControls.toolbarIndex(ViewerControls.DOCK_TOP, 3));
        assertEquals(2, ViewerControls.toolbarIndex(ViewerControls.DOCK_BOTTOM, 3));
        assertEquals(0, ViewerControls.toolbarIndex(ViewerControls.DOCK_BOTTOM, 1));
        assertEquals(0, ViewerControls.toolbarIndex(ViewerControls.DOCK_BOTTOM, 0));

        assertEquals(13f, ViewerControls.scaledButtonTextSizeSp(100), 0.001f);
        assertEquals(13f * 0.75f, ViewerControls.scaledButtonTextSizeSp(10), 0.001f);
        assertEquals(13f * 1.50f, ViewerControls.scaledButtonTextSizeSp(250), 0.001f);

        assertEquals(48, ViewerControls.scaledButtonMinHeightDp(100, false));
        assertEquals(36, ViewerControls.scaledButtonMinHeightDp(100, true));
        assertTrue(ViewerControls.scaledButtonMinHeightDp(150, false) > ViewerControls.scaledButtonMinHeightDp(100, false));
        assertTrue(ViewerControls.scaledButtonMinHeightDp(100, true) < ViewerControls.scaledButtonMinHeightDp(100, false));

        assertTrue(ViewerControls.buttonVerticalPaddingDp(true) < ViewerControls.buttonVerticalPaddingDp(false));
        assertTrue(ViewerControls.toolbarVerticalPaddingDp(true) < ViewerControls.toolbarVerticalPaddingDp(false));

        assertEquals(View.LAYOUT_DIRECTION_RTL, ViewerControls.toolbarLayoutDirection(true));
        assertEquals(View.LAYOUT_DIRECTION_LTR, ViewerControls.toolbarLayoutDirection(false));

        for (int step = 0; step <= ViewerControls.CONTROL_SCALE_MAX_PROGRESS; step++) {
            int scale = ViewerControls.progressToControlScale(step);
            assertEquals(step, ViewerControls.controlScaleProgress(scale));
        }
    }

    @Test public void directTerminalOptInDefaultsFalseAndTogglesCleanly() {
        assertFalse(ViewerControls.isDirectTerminalOptIn(null));
        MemoryPrefs prefs = new MemoryPrefs();
        assertFalse("Direct Terminal opt-in must default to false", ViewerControls.isDirectTerminalOptIn(prefs));
        ViewerControls.setDirectTerminalOptIn(prefs, true);
        assertTrue(ViewerControls.isDirectTerminalOptIn(prefs));
        ViewerControls.setDirectTerminalOptIn(prefs, false);
        assertFalse(ViewerControls.isDirectTerminalOptIn(prefs));
    }

    @Test public void backCallbackHelpersIgnoreNullInputsSafely() {
        assertNull(ViewerControls.registerBackCallback(null, () -> {}));
        assertNull(ViewerControls.registerBackCallback(null, null));
        ViewerControls.unregisterBackCallback(null, null);
        ViewerControls.unregisterBackCallback(null, new Object());
    }
}
