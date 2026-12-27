package today.developing.id.launchpad;

import org.junit.Test;

import java.util.HashMap;
import java.util.Map;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertThrows;
import static org.junit.Assert.assertTrue;

/**
 * Pure JVM parity and boundary tests for {@link GamepadBridge} (#28275, #28041).
 * Zero Android runtime dependency.
 */
public final class GamepadBridge1839zTest {
    private static final float EPS = 1e-4f;

    // Android InputDevice / KeyEvent numeric constants verified against android-35 android.jar.
    private static final int SOURCE_KEYBOARD = 257;
    private static final int SOURCE_DPAD = 513;
    private static final int SOURCE_GAMEPAD = 1025;
    private static final int SOURCE_JOYSTICK = 16777232;

    private static final int KEYCODE_BACK = 4;
    private static final int KEYCODE_DPAD_UP = 19;
    private static final int KEYCODE_DPAD_RIGHT = 22;
    private static final int KEYCODE_BUTTON_A = 96;
    private static final int KEYCODE_BUTTON_B = 97;
    private static final int KEYCODE_BUTTON_MODE = 110;

    @Test
    public void deadzoneAndTriggerThresholdClampAndRejectNonFiniteValues() {
        assertEquals(0f, GamepadBridge.clampDeadzone(-0.5f), EPS);
        assertEquals(GamepadBridge.MAX_DEADZONE, GamepadBridge.clampDeadzone(1.5f), EPS);
        assertEquals(GamepadBridge.DEFAULT_DEADZONE, GamepadBridge.clampDeadzone(Float.NaN), EPS);
        assertEquals(GamepadBridge.DEFAULT_DEADZONE, GamepadBridge.clampDeadzone(Float.POSITIVE_INFINITY), EPS);

        assertEquals(GamepadBridge.MIN_TRIGGER_THRESHOLD, GamepadBridge.clampTriggerThreshold(-1f), EPS);
        assertEquals(GamepadBridge.MAX_TRIGGER_THRESHOLD, GamepadBridge.clampTriggerThreshold(2f), EPS);
        assertEquals(GamepadBridge.DEFAULT_TRIGGER_THRESHOLD, GamepadBridge.clampTriggerThreshold(Float.NaN), EPS);
        assertEquals(GamepadBridge.DEFAULT_TRIGGER_THRESHOLD, GamepadBridge.clampTriggerThreshold(Float.NEGATIVE_INFINITY), EPS);
    }

    @Test
    public void radialDeadzonePreservesDirectionAndClampsUnitCircle() {
        assertArrayEquals(new float[]{0f, 0f}, GamepadBridge.applyRadialDeadzone(0.1f, 0.1f, 0.15f), EPS);
        assertArrayEquals(new float[]{0f, 0f}, GamepadBridge.applyRadialDeadzone(Float.NaN, 0.5f, 0.15f), EPS);
        assertArrayEquals(new float[]{0f, 0f}, GamepadBridge.applyRadialDeadzone(0.5f, Float.POSITIVE_INFINITY, 0.15f), EPS);

        float[] cardinal = GamepadBridge.applyRadialDeadzone(0.6f, 0f, 0.2f);
        assertEquals(0.5f, cardinal[0], EPS);
        assertEquals(0f, cardinal[1], EPS);

        float[] diagonal = GamepadBridge.applyRadialDeadzone(1f, 1f, 0.2f);
        double mag = Math.hypot(diagonal[0], diagonal[1]);
        assertEquals(1.0, mag, 1e-3);
        assertEquals(diagonal[0], diagonal[1], EPS);
    }

    @Test
    public void unipolarAndBipolarAxisAndTriggerAndHatNormalization() {
        // Bipolar range [-100, 100] with deadzone 0.2
        assertEquals(0f, GamepadBridge.normalizeAxis(0f, -100f, 100f, 0.2f), EPS);
        assertEquals(0.5f, GamepadBridge.normalizeAxis(60f, -100f, 100f, 0.2f), EPS);
        assertEquals(-1f, GamepadBridge.normalizeAxis(-150f, -100f, 100f, 0.2f), EPS);

        // Unipolar range [0, 255]
        assertEquals(0f, GamepadBridge.normalizeAxis(10f, 0f, 255f, 0.2f), EPS);
        assertEquals(1f, GamepadBridge.normalizeAxis(255f, 0f, 255f, 0.2f), EPS);

        // Invalid range fails closed
        assertEquals(0f, GamepadBridge.normalizeAxis(5f, 10f, 10f, 0.1f), EPS);
        assertEquals(0f, GamepadBridge.normalizeAxis(5f, 20f, 10f, 0.1f), EPS);

        // Triggers and hats
        assertEquals(0.5f, GamepadBridge.normalizeTrigger(128f, 0f, 256f), EPS);
        assertEquals(0f, GamepadBridge.normalizeTrigger(-5f, 0f, 256f), EPS);
        assertEquals(1f, GamepadBridge.normalizeTrigger(999f, 0f, 256f), EPS);
        assertEquals(0f, GamepadBridge.normalizeTrigger(Float.NaN, 0f, 1f), EPS);

        assertEquals(-1f, GamepadBridge.normalizeHat(-0.5f), EPS);
        assertEquals(1f, GamepadBridge.normalizeHat(0.5f), EPS);
        assertEquals(0f, GamepadBridge.normalizeHat(0.49f), EPS);
        assertEquals(0f, GamepadBridge.normalizeHat(Float.NaN), EPS);

        // Dominant axis selection
        assertEquals(-0.8f, GamepadBridge.selectAxis(0.3f, -0.8f), EPS);
        assertEquals(0.6f, GamepadBridge.selectAxis(0.6f, -0.6f), EPS);
        assertEquals(0.4f, GamepadBridge.selectAxis(Float.NaN, 0.4f), EPS);
    }

    @Test
    public void sourceBitmasksAndButtonOverridesEnforcePrecedenceAndImmutability() {
        assertTrue(GamepadBridge.isGamepadSource(SOURCE_GAMEPAD));
        assertTrue(GamepadBridge.isGamepadSource(SOURCE_JOYSTICK));
        assertTrue(GamepadBridge.isGamepadSource(SOURCE_DPAD));
        assertFalse(GamepadBridge.isGamepadSource(SOURCE_KEYBOARD));

        assertTrue(GamepadBridge.isMotionSource(SOURCE_JOYSTICK));
        assertTrue(GamepadBridge.isMotionSource(SOURCE_DPAD));
        assertFalse(GamepadBridge.isMotionSource(SOURCE_GAMEPAD));

        String[] defaults = GamepadBridge.defaultButtonNames();
        assertEquals(17, defaults.length);
        assertTrue(GamepadBridge.isStandardButtonName("a"));
        assertTrue(GamepadBridge.isStandardButtonName("mode"));
        assertFalse(GamepadBridge.isStandardButtonName("turbo"));
        assertFalse(GamepadBridge.isStandardButtonName(null));

        GamepadBridge bridge = new GamepadBridge();
        assertFalse(bridge.hasWebView());
        assertEquals(0, bridge.getCachedDeviceCount());
        assertEquals(0, bridge.cachedMotionDeviceCount());
        assertEquals("a", bridge.resolveButton(KEYCODE_BUTTON_A));
        assertEquals("mode", bridge.resolveButton(KEYCODE_BUTTON_MODE));
        assertNull(bridge.resolveButton(KEYCODE_BACK));

        bridge.setButtonMapping(KEYCODE_BUTTON_A, "  confirm  ");
        assertTrue(bridge.hasButtonOverride(KEYCODE_BUTTON_A));
        assertTrue(bridge.hasButtonMapping(KEYCODE_BUTTON_A));
        assertEquals(1, bridge.buttonMappingCount());
        assertEquals("confirm", bridge.resolveButton(KEYCODE_BUTTON_A));

        Map<Integer, String> snapshot = bridge.getButtonMappings();
        assertThrows(UnsupportedOperationException.class, () -> snapshot.put(KEYCODE_BUTTON_B, "cancel"));

        // Blank string removes override and restores default
        bridge.setButtonMapping(KEYCODE_BUTTON_A, "   ");
        assertFalse(bridge.hasButtonOverride(KEYCODE_BUTTON_A));
        assertEquals("a", bridge.resolveButton(KEYCODE_BUTTON_A));

        bridge.setButtonMapping(KEYCODE_BACK, "menu");
        assertEquals("menu", bridge.resolveButton(KEYCODE_BACK));
        bridge.clearButtonMappings();
        assertEquals(0, bridge.buttonMappingCount());
        assertNull(bridge.resolveButton(KEYCODE_BACK));

        Map<Integer, String> map = new HashMap<Integer, String>();
        map.put(KEYCODE_DPAD_UP, "jump");
        assertEquals("jump", GamepadBridge.mapKeyEventCode(KEYCODE_DPAD_UP, map));
        assertEquals("right", GamepadBridge.mapKeyEventCode(KEYCODE_DPAD_RIGHT, map));
    }

    @Test
    public void jsonPayloadsEscapeSpecialCharactersAndFormatFloatsCleanly() {
        assertEquals("0", GamepadBridge.formatFloat(Float.NaN));
        assertEquals("0", GamepadBridge.formatFloat(Float.POSITIVE_INFINITY));
        assertEquals("0", GamepadBridge.formatFloat(-0.00001f));
        assertEquals("0.25", GamepadBridge.formatFloat(0.2500f));
        assertEquals("-1", GamepadBridge.formatFloat(-1.0f));

        String escaped = GamepadBridge.escapeJson("Pad \"Pro\"\\\n\t\u0007\u2028\u2029");
        assertEquals("Pad \\\"Pro\\\"\\\\\\n\\t\\u0007\\u2028\\u2029", escaped);
        assertEquals("null", GamepadBridge.quoteJson(null));

        String btnJson = GamepadBridge.toJsEventPayload(7, "8BitDo \"SN30\"", "a", KEYCODE_BUTTON_A, true, 12345L);
        assertTrue(btnJson.contains("\"type\":\"button\""));
        assertTrue(btnJson.contains("\"deviceId\":7"));
        assertTrue(btnJson.contains("\"device\":\"8BitDo \\\"SN30\\\"\""));
        assertTrue(btnJson.contains("\"pressed\":true"));
        assertEquals("window.__idNativeGamepad&&window.__idNativeGamepad(" + btnJson + ")",
                GamepadBridge.toJsScript(btnJson));
        assertEquals("window.__idNativeGamepad&&window.__idNativeGamepad(null)",
                GamepadBridge.toJsScript(null));

        String motionJson = GamepadBridge.toJsEventPayload(
                3, null, 0.5f, -0.25f, 0f, 1f, 0.8f, 0.1f, -0.9f, 0.8f, true, false, 999L);
        assertTrue(motionJson.contains("\"type\":\"motion\""));
        assertTrue(motionJson.contains("\"device\":\"\""));
        assertTrue(motionJson.contains("\"dpad\":{\"up\":false,\"down\":true,\"left\":true,\"right\":false}"));
        assertTrue(motionJson.contains("\"ltPressed\":true,\"rtPressed\":false"));

        GamepadBridge bridge = new GamepadBridge();
        bridge.setDeadzone(0.25f);
        assertTrue(bridge.isInDeadzone(0.25f));
        assertTrue(bridge.isInDeadzone(Float.NaN));
        assertFalse(bridge.isInDeadzone(-0.26f));
        bridge.setTriggerThreshold(0.4f);
        assertTrue(bridge.isTriggerPressed(0.4f));
        assertFalse(bridge.isTriggerPressed(0.39f));
        assertFalse(bridge.isTriggerPressed(Float.NaN));
    }
}
