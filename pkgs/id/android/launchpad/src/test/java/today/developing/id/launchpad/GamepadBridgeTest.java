package today.developing.id.launchpad;

import org.junit.Test;

import java.util.HashMap;
import java.util.Map;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/**
 * Pure JVM oracle tests for {@link GamepadBridge} and {@link ViewerControls#safePadding}
 * (#28275, #28041). Zero {@code org.json} or Android runtime dependency.
 */
public class GamepadBridgeTest {
    private static final float EPS = 1e-4f;

    // Android InputDevice/KeyEvent numeric constants verified against android-35 android.jar.
    private static final int SOURCE_KEYBOARD = 257;
    private static final int SOURCE_DPAD = 513;
    private static final int SOURCE_GAMEPAD = 1025;
    private static final int SOURCE_JOYSTICK = 16777232;

    private static final int KEYCODE_BACK = 4;
    private static final int KEYCODE_DPAD_UP = 19;
    private static final int KEYCODE_DPAD_DOWN = 20;
    private static final int KEYCODE_DPAD_LEFT = 21;
    private static final int KEYCODE_DPAD_RIGHT = 22;
    private static final int KEYCODE_BUTTON_A = 96;
    private static final int KEYCODE_BUTTON_B = 97;
    private static final int KEYCODE_BUTTON_X = 99;
    private static final int KEYCODE_BUTTON_Y = 100;
    private static final int KEYCODE_BUTTON_L1 = 102;
    private static final int KEYCODE_BUTTON_R1 = 103;
    private static final int KEYCODE_BUTTON_L2 = 104;
    private static final int KEYCODE_BUTTON_R2 = 105;
    private static final int KEYCODE_BUTTON_THUMBL = 106;
    private static final int KEYCODE_BUTTON_THUMBR = 107;
    private static final int KEYCODE_BUTTON_START = 108;
    private static final int KEYCODE_BUTTON_SELECT = 109;
    private static final int KEYCODE_BUTTON_MODE = 110;

    @Test
    public void deadzoneClampsAndRescalesSmoothly() {
        assertEquals(0f, GamepadBridge.applyDeadzone(0f, 0.15f), EPS);
        assertEquals(0f, GamepadBridge.applyDeadzone(0.15f, 0.15f), EPS);
        assertEquals(0f, GamepadBridge.applyDeadzone(-0.149f, 0.15f), EPS);
        assertEquals(1f, GamepadBridge.applyDeadzone(1f, 0.15f), EPS);
        assertEquals(-1f, GamepadBridge.applyDeadzone(-1f, 0.15f), EPS);
        assertEquals(1f, GamepadBridge.applyDeadzone(1.8f, 0.15f), EPS);
        assertEquals(-1f, GamepadBridge.applyDeadzone(-2.0f, 0.15f), EPS);
        // Midpoint between 0.2 and 1.0 is 0.6 -> rescaled to 0.5.
        assertEquals(0.5f, GamepadBridge.applyDeadzone(0.6f, 0.2f), EPS);
        assertEquals(-0.5f, GamepadBridge.applyDeadzone(-0.6f, 0.2f), EPS);
        // Non-finite inputs fail closed to 0.
        assertEquals(0f, GamepadBridge.applyDeadzone(Float.NaN, 0.15f), EPS);
        assertEquals(0f, GamepadBridge.applyDeadzone(Float.POSITIVE_INFINITY, 0.15f), EPS);
        assertEquals(0f, GamepadBridge.applyDeadzone(Float.NEGATIVE_INFINITY, 0.15f), EPS);
    }

    @Test
    public void clampDeadzoneAndThresholdEnforceSafeBounds() {
        assertEquals(GamepadBridge.DEFAULT_DEADZONE, GamepadBridge.clampDeadzone(Float.NaN), EPS);
        assertEquals(GamepadBridge.DEFAULT_DEADZONE, GamepadBridge.clampDeadzone(Float.POSITIVE_INFINITY), EPS);
        assertEquals(0f, GamepadBridge.clampDeadzone(-0.5f), EPS);
        assertEquals(GamepadBridge.MAX_DEADZONE, GamepadBridge.clampDeadzone(1.0f), EPS);

        assertEquals(GamepadBridge.DEFAULT_TRIGGER_THRESHOLD, GamepadBridge.clampTriggerThreshold(Float.NaN), EPS);
        assertEquals(0.01f, GamepadBridge.clampTriggerThreshold(-1f), EPS);
        assertEquals(0.99f, GamepadBridge.clampTriggerThreshold(2f), EPS);
    }

    @Test
    public void normalizeAxisHandlesBipolarUnipolarAndDegenerateRanges() {
        assertEquals(0f, GamepadBridge.normalizeAxis(127.5f, 0f, 255f, 0.55f), EPS);
        assertEquals(1f, GamepadBridge.normalizeAxis(255f, 0f, 255f, 0.1f), EPS);
        assertEquals(0f, GamepadBridge.normalizeAxis(0f, -128f, 128f, 0.1f), EPS);
        assertEquals(-1f, GamepadBridge.normalizeAxis(-128f, -128f, 128f, 0.1f), EPS);
        assertEquals(1f, GamepadBridge.normalizeAxis(128f, -128f, 128f, 0.1f), EPS);
        assertEquals(0f, GamepadBridge.normalizeAxis(0.5f, 1f, 1f, 0.1f), EPS);
        assertEquals(0f, GamepadBridge.normalizeAxis(0.5f, 2f, 1f, 0.1f), EPS);
        assertEquals(0f, GamepadBridge.normalizeAxis(Float.NaN, -1f, 1f, 0.1f), EPS);
    }

    @Test
    public void normalizeTriggerAndThresholdWork() {
        GamepadBridge bridge = new GamepadBridge();
        assertEquals(0f, GamepadBridge.normalizeTrigger(-10f, 0f, 255f), EPS);
        assertEquals(0.5f, GamepadBridge.normalizeTrigger(127.5f, 0f, 255f), EPS);
        assertEquals(1f, GamepadBridge.normalizeTrigger(300f, 0f, 255f), EPS);
        assertEquals(0f, GamepadBridge.normalizeTrigger(Float.NaN, 0f, 1f), EPS);

        assertFalse(bridge.isTriggerPressed(0.24f));
        assertTrue(bridge.isTriggerPressed(0.25f));
        assertTrue(bridge.isTriggerPressed(1.0f));
        assertFalse(bridge.isTriggerPressed(Float.NaN));

        bridge.setTriggerThreshold(0.7f);
        assertEquals(0.7f, bridge.getTriggerThreshold(), EPS);
        assertFalse(bridge.isTriggerPressed(0.69f));
        assertTrue(bridge.isTriggerPressed(0.7f));
    }

    @Test
    public void normalizeHatAndSelectAxisMatchControllerConventions() {
        assertEquals(-1f, GamepadBridge.normalizeHat(-1f), EPS);
        assertEquals(-1f, GamepadBridge.normalizeHat(-0.5f), EPS);
        assertEquals(0f, GamepadBridge.normalizeHat(-0.49f), EPS);
        assertEquals(0f, GamepadBridge.normalizeHat(0.49f), EPS);
        assertEquals(1f, GamepadBridge.normalizeHat(0.5f), EPS);
        assertEquals(1f, GamepadBridge.normalizeHat(1f), EPS);
        assertEquals(0f, GamepadBridge.normalizeHat(Float.NaN), EPS);

        assertEquals(0.4f, GamepadBridge.selectAxis(0.4f, 0.2f), EPS);
        assertEquals(-0.8f, GamepadBridge.selectAxis(0.1f, -0.8f), EPS);
        assertEquals(0.5f, GamepadBridge.selectAxis(Float.NaN, 0.5f), EPS);
    }

    @Test
    public void sourceBitmaskRejectsPlainKeyboardAndAcceptsControllers() {
        assertFalse(GamepadBridge.isGamepadSource(SOURCE_KEYBOARD));
        assertTrue(GamepadBridge.isGamepadSource(SOURCE_GAMEPAD));
        assertTrue(GamepadBridge.isGamepadSource(SOURCE_GAMEPAD | SOURCE_KEYBOARD));
        assertTrue(GamepadBridge.isGamepadSource(SOURCE_DPAD));
        assertTrue(GamepadBridge.isGamepadSource(SOURCE_JOYSTICK));

        assertFalse(GamepadBridge.isMotionSource(SOURCE_GAMEPAD));
        assertFalse(GamepadBridge.isMotionSource(SOURCE_KEYBOARD));
        assertTrue(GamepadBridge.isMotionSource(SOURCE_JOYSTICK));
        assertTrue(GamepadBridge.isMotionSource(SOURCE_DPAD));
    }

    @Test
    public void mapsStandardFaceShoulderThumbStartSelectAndDpadKeys() {
        assertEquals("a", GamepadBridge.mapKeyEventCode(KEYCODE_BUTTON_A));
        assertEquals("b", GamepadBridge.mapKeyEventCode(KEYCODE_BUTTON_B));
        assertEquals("x", GamepadBridge.mapKeyEventCode(KEYCODE_BUTTON_X));
        assertEquals("y", GamepadBridge.mapKeyEventCode(KEYCODE_BUTTON_Y));
        assertEquals("lb", GamepadBridge.mapKeyEventCode(KEYCODE_BUTTON_L1));
        assertEquals("rb", GamepadBridge.mapKeyEventCode(KEYCODE_BUTTON_R1));
        assertEquals("lt", GamepadBridge.mapKeyEventCode(KEYCODE_BUTTON_L2));
        assertEquals("rt", GamepadBridge.mapKeyEventCode(KEYCODE_BUTTON_R2));
        assertEquals("l3", GamepadBridge.mapKeyEventCode(KEYCODE_BUTTON_THUMBL));
        assertEquals("r3", GamepadBridge.mapKeyEventCode(KEYCODE_BUTTON_THUMBR));
        assertEquals("start", GamepadBridge.mapKeyEventCode(KEYCODE_BUTTON_START));
        assertEquals("select", GamepadBridge.mapKeyEventCode(KEYCODE_BUTTON_SELECT));
        assertEquals("mode", GamepadBridge.mapKeyEventCode(KEYCODE_BUTTON_MODE));
        assertEquals("up", GamepadBridge.mapKeyEventCode(KEYCODE_DPAD_UP));
        assertEquals("down", GamepadBridge.mapKeyEventCode(KEYCODE_DPAD_DOWN));
        assertEquals("left", GamepadBridge.mapKeyEventCode(KEYCODE_DPAD_LEFT));
        assertEquals("right", GamepadBridge.mapKeyEventCode(KEYCODE_DPAD_RIGHT));
        assertNull(GamepadBridge.mapKeyEventCode(KEYCODE_BACK));
    }

    @Test
    public void customButtonMappingOverridesAndResetsCleanly() {
        GamepadBridge bridge = new GamepadBridge();
        assertEquals("a", bridge.resolveButton(KEYCODE_BUTTON_A));

        bridge.setButtonMapping(KEYCODE_BUTTON_A, "confirm");
        bridge.setButtonMapping(KEYCODE_BUTTON_B, "  cancel  ");
        assertEquals("confirm", bridge.resolveButton(KEYCODE_BUTTON_A));
        assertEquals("cancel", bridge.resolveButton(KEYCODE_BUTTON_B));
        assertEquals(2, bridge.getButtonMappings().size());

        // Blank or null restores the default mapping.
        bridge.setButtonMapping(KEYCODE_BUTTON_A, "   ");
        assertEquals("a", bridge.resolveButton(KEYCODE_BUTTON_A));
        bridge.clearButtonMapping(KEYCODE_BUTTON_B);
        assertEquals("b", bridge.resolveButton(KEYCODE_BUTTON_B));

        Map<Integer, String> staticOverrides = new HashMap<Integer, String>();
        staticOverrides.put(Integer.valueOf(KEYCODE_BUTTON_X), "dash");
        assertEquals("dash", GamepadBridge.mapKeyEventCode(KEYCODE_BUTTON_X, staticOverrides));
        assertEquals("y", GamepadBridge.mapKeyEventCode(KEYCODE_BUTTON_Y, staticOverrides));

        bridge.setButtonMapping(KEYCODE_BUTTON_Y, "menu");
        bridge.clearButtonMappings();
        assertEquals("y", bridge.resolveButton(KEYCODE_BUTTON_Y));
        assertTrue(bridge.getButtonMappings().isEmpty());
    }

    @Test
    public void escapesJsonAndFormatsFloatsSafely() {
        String raw = "Pad \"Pro\"\\v2\n\t\r\b\f\u0007\u2028\u2029";
        String escaped = GamepadBridge.escapeJson(raw);
        assertEquals("Pad \\\"Pro\\\"\\\\v2\\n\\t\\r\\b\\f\\u0007\\u2028\\u2029", escaped);
        assertEquals("null", GamepadBridge.quoteJson(null));

        assertEquals("0", GamepadBridge.formatFloat(0f));
        assertEquals("0", GamepadBridge.formatFloat(-0.0f));
        assertEquals("0", GamepadBridge.formatFloat(Float.NaN));
        assertEquals("0", GamepadBridge.formatFloat(Float.POSITIVE_INFINITY));
        assertEquals("0.5", GamepadBridge.formatFloat(0.5f));
        assertEquals("-0.25", GamepadBridge.formatFloat(-0.25f));
        assertEquals("1", GamepadBridge.formatFloat(1.0f));
    }

    @Test
    public void buildsCleanButtonAndMotionJsPayloads() {
        String buttonJson = GamepadBridge.toJsEventPayload(
                7, "Xbox \"Elite\"", "a", KEYCODE_BUTTON_A, true, 4242L);
        assertEquals(
                "{\"type\":\"button\",\"deviceId\":7,\"device\":\"Xbox \\\"Elite\\\"\",\"button\":\"a\",\"keyCode\":96,\"pressed\":true,\"timestamp\":4242}",
                buttonJson);
        assertEquals(
                "window.__idNativeGamepad&&window.__idNativeGamepad(" + buttonJson + ")",
                GamepadBridge.toJsScript(buttonJson));

        String motionJson = GamepadBridge.toJsEventPayload(
                7, "Pad\n1", 0.5f, -0.25f, 0f, Float.NaN, 0.75f, 0f, -1f, 1f, true, false, 9999L);
        assertEquals(
                "{\"type\":\"motion\",\"deviceId\":7,\"device\":\"Pad\\n1\",\"lx\":0.5,\"ly\":-0.25,\"rx\":0,\"ry\":0,\"lt\":0.75,\"rt\":0,\"hatX\":-1,\"hatY\":1,\"dpad\":{\"up\":false,\"down\":true,\"left\":true,\"right\":false},\"ltPressed\":true,\"rtPressed\":false,\"timestamp\":9999}",
                motionJson);
    }

    @Test
    public void safePaddingProtectsWindowedModeAndKeepsFullscreenEdgeToEdge() {
        assertArrayEquals(
                new int[]{10, 48, 12, 34},
                ViewerControls.safePadding(0, 4, 0, 2, 10, 44, 12, 32, false));
        assertArrayEquals(
                new int[]{0, 4, 0, 282},
                ViewerControls.safePadding(0, 4, 0, 2, 10, 44, 12, 280, true));
        assertArrayEquals(
                new int[]{2, 4, 6, 8},
                ViewerControls.safePadding(2, 4, 6, 8, -5, -1, -3, -2, false));
    }

    @Test
    public void radialDeadzoneScalesSmoothlyAndClampsUnitCircle() {
        assertArrayEquals(new float[]{0f, 0f}, GamepadBridge.applyRadialDeadzone(0f, 0f, 0.2f), EPS);
        assertArrayEquals(new float[]{0f, 0f}, GamepadBridge.applyRadialDeadzone(0.14f, 0.14f, 0.2f), EPS);
        assertArrayEquals(new float[]{0.5f, 0f}, GamepadBridge.applyRadialDeadzone(0.6f, 0f, 0.2f), EPS);
        assertArrayEquals(new float[]{0f, -1f}, GamepadBridge.applyRadialDeadzone(0f, -1f, 0.2f), EPS);
        float[] diag = GamepadBridge.applyRadialDeadzone(1f, 1f, 0.2f);
        assertEquals(1.0, Math.hypot(diag[0], diag[1]), 1e-3);
        assertEquals(diag[0], diag[1], EPS);
        assertArrayEquals(new float[]{0f, 0f}, GamepadBridge.applyRadialDeadzone(Float.NaN, 0.5f, 0.2f), EPS);
        assertArrayEquals(new float[]{0f, 0f}, GamepadBridge.applyRadialDeadzone(0.5f, Float.POSITIVE_INFINITY, 0.2f), EPS);
    }

    @Test
    public void clearDeviceMotionCacheHandlesUnknownAndKnownDevicesSafely() {
        GamepadBridge bridge = new GamepadBridge();
        bridge.clearDeviceMotionCache(42);
        bridge.resetMotionCache();
        assertEquals(GamepadBridge.DEFAULT_DEADZONE, bridge.getDeadzone(), EPS);
    }

    @Test
    public void introspectionHelpersTrackStateMappingsAndDeadzone() {
        GamepadBridge bridge = new GamepadBridge();
        assertEquals(false, bridge.hasWebView());
        assertEquals(0, bridge.cachedMotionDeviceCount());
        assertEquals(0, bridge.buttonMappingCount());
        assertEquals(false, bridge.hasButtonMapping(96));

        bridge.setButtonMapping(96, "jump");
        assertEquals(true, bridge.hasButtonMapping(96));
        assertEquals(1, bridge.buttonMappingCount());
        bridge.clearButtonMapping(96);
        assertEquals(false, bridge.hasButtonMapping(96));
        assertEquals(0, bridge.buttonMappingCount());

        bridge.setDeadzone(0.25f);
        assertEquals(true, bridge.isInDeadzone(0.0f));
        assertEquals(true, bridge.isInDeadzone(-0.25f));
        assertEquals(false, bridge.isInDeadzone(0.26f));
        assertEquals(true, bridge.isInDeadzone(Float.NaN));
        assertEquals(true, bridge.isInDeadzone(Float.POSITIVE_INFINITY));
    }
}
