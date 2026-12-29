package today.developing.id.launchpad;

import java.util.Collections;
import java.util.Map;
import org.junit.Test;
import static org.junit.Assert.*;

/**
 * Pure-JVM boundary and serialization regression tests for GamepadBridge:
 * deadzone/radial-deadzone rescaling, unipolar/bipolar axis and trigger
 * normalization, button override lifecycle, float formatting, and JSON escaping.
 */
public class GamepadBridge0020zTest {
    @Test
    public void deadzoneAndRadialDeadzoneRescaleAndClampCleanly() {
        assertEquals(GamepadBridge.DEFAULT_DEADZONE, GamepadBridge.clampDeadzone(Float.NaN), 1e-6f);
        assertEquals(0f, GamepadBridge.clampDeadzone(-0.5f), 1e-6f);
        assertEquals(GamepadBridge.MAX_DEADZONE, GamepadBridge.clampDeadzone(1.0f), 1e-6f);

        assertEquals(0f, GamepadBridge.applyDeadzone(Float.NaN, 0.2f), 1e-6f);
        assertEquals(0f, GamepadBridge.applyDeadzone(0.2f, 0.2f), 1e-6f);
        assertEquals(0.5f, GamepadBridge.applyDeadzone(0.6f, 0.2f), 1e-5f);
        assertEquals(-0.5f, GamepadBridge.applyDeadzone(-0.6f, 0.2f), 1e-5f);
        assertEquals(1f, GamepadBridge.applyDeadzone(1.5f, 0.2f), 1e-5f);

        // Radial deadzone: diagonal (1, 1) clamps to unit circle magnitude 1.0.
        float[] inside = GamepadBridge.applyRadialDeadzone(0.1f, 0.1f, 0.2f);
        assertEquals(0f, inside[0], 1e-6f);
        assertEquals(0f, inside[1], 1e-6f);

        float[] diag = GamepadBridge.applyRadialDeadzone(1f, 1f, 0.2f);
        double mag = Math.hypot(diag[0], diag[1]);
        assertEquals(1.0, mag, 1e-4);

        float[] nanPair = GamepadBridge.applyRadialDeadzone(Float.NaN, 0.5f, 0.2f);
        assertEquals(0f, nanPair[0], 1e-6f);
        assertEquals(0f, nanPair[1], 1e-6f);
    }

    @Test
    public void axisTriggerHatAndSelectAxisHandleArbitraryRanges() {
        assertEquals(0f, GamepadBridge.normalizeAxis(0.5f, 1f, 1f, 0f), 1e-6f);
        assertEquals(0f, GamepadBridge.normalizeAxis(0.5f, 2f, 1f, 0f), 1e-6f);
        // Unipolar [0, 100] maps to [0, 1].
        assertEquals(0.5f, GamepadBridge.normalizeAxis(50f, 0f, 100f, 0f), 1e-5f);
        // Bipolar [-100, 100] maps midpoint 0 to 0 and 100 to 1.
        assertEquals(0f, GamepadBridge.normalizeAxis(0f, -100f, 100f, 0f), 1e-5f);
        assertEquals(1f, GamepadBridge.normalizeAxis(100f, -100f, 100f, 0f), 1e-5f);

        assertEquals(0.5f, GamepadBridge.normalizeTrigger(128f, 0f, 256f), 1e-5f);
        assertEquals(0f, GamepadBridge.normalizeTrigger(Float.NaN, 0f, 1f), 1e-6f);

        assertEquals(-1f, GamepadBridge.normalizeHat(-0.5f), 1e-6f);
        assertEquals(0f, GamepadBridge.normalizeHat(-0.49f), 1e-6f);
        assertEquals(0f, GamepadBridge.normalizeHat(0.49f), 1e-6f);
        assertEquals(1f, GamepadBridge.normalizeHat(0.5f), 1e-6f);
        assertEquals(0f, GamepadBridge.normalizeHat(Float.POSITIVE_INFINITY), 1e-6f);

        assertEquals(-0.8f, GamepadBridge.selectAxis(0.3f, -0.8f), 1e-6f);
        assertEquals(0.7f, GamepadBridge.selectAxis(0.7f, -0.7f), 1e-6f);
        assertEquals(0.4f, GamepadBridge.selectAxis(Float.NaN, 0.4f), 1e-6f);
    }

    @Test
    public void instanceConfigurationAndButtonOverridesWorkWithoutWebView() {
        GamepadBridge bridge = new GamepadBridge();
        assertFalse(bridge.hasWebView());
        assertEquals(0, bridge.getCachedDeviceCount());
        assertEquals(0, bridge.cachedMotionDeviceCount());
        assertFalse(bridge.handleKeyEvent(null));
        assertFalse(bridge.handleMotionEvent(null));

        bridge.setDeadzone(0.3f);
        assertEquals(0.3f, bridge.getDeadzone(), 1e-6f);
        assertTrue(bridge.isInDeadzone(0.3f));
        assertTrue(bridge.isInDeadzone(Float.NaN));
        assertFalse(bridge.isInDeadzone(0.31f));

        bridge.setTriggerThreshold(0.4f);
        assertEquals(0.4f, bridge.getTriggerThreshold(), 1e-6f);
        assertTrue(bridge.isTriggerPressed(0.4f));
        assertFalse(bridge.isTriggerPressed(0.39f));
        assertFalse(bridge.isTriggerPressed(Float.NaN));

        assertEquals(17, GamepadBridge.defaultButtonNames().length);
        assertTrue(GamepadBridge.isStandardButtonName("start"));
        assertFalse(GamepadBridge.isStandardButtonName("turbo"));
        assertFalse(GamepadBridge.isStandardButtonName(null));

        bridge.setButtonMapping(999, "  jump  ");
        assertTrue(bridge.hasButtonOverride(999));
        assertTrue(bridge.hasButtonMapping(999));
        assertEquals(1, bridge.buttonMappingCount());
        assertEquals("jump", bridge.resolveButton(999));
        Map<Integer, String> snapshot = bridge.getButtonMappings();
        assertThrows(UnsupportedOperationException.class, () -> snapshot.put(1, "x"));

        bridge.setButtonMapping(999, "   ");
        assertFalse(bridge.hasButtonOverride(999));
        assertEquals(0, bridge.buttonMappingCount());
        assertNull(GamepadBridge.mapKeyEventCode(999, Collections.singletonMap(999, "  ")));

        bridge.clearDeviceMotionCache(42);
        bridge.resetMotionCache();
        bridge.clearButtonMappings();
    }

    @Test
    public void jsonSerializationEscapingAndFloatFormattingAreSafeForWebViewEval() {
        assertEquals("0", GamepadBridge.formatFloat(Float.NaN));
        assertEquals("0", GamepadBridge.formatFloat(Float.NEGATIVE_INFINITY));
        assertEquals("0", GamepadBridge.formatFloat(-0.00001f));
        assertEquals("0.5", GamepadBridge.formatFloat(0.5f));
        assertEquals("-0.1235", GamepadBridge.formatFloat(-0.12346f));

        assertEquals("null", GamepadBridge.quoteJson(null));
        String escaped = GamepadBridge.escapeJson("a\"b\\c\nd\u2028e\u2029\u0001");
        assertFalse(escaped.contains("\n"));
        assertTrue(escaped.contains("\\u2028"));
        assertTrue(escaped.contains("\\u2029"));
        assertTrue(escaped.contains("\\u0001"));

        String buttonJson = GamepadBridge.toJsEventPayload(3, "Pad \"Pro\"", "a", 96, true, 12345L);
        assertTrue(buttonJson.contains("\"type\":\"button\""));
        assertTrue(buttonJson.contains("\"deviceId\":3"));
        assertTrue(buttonJson.contains("\"pressed\":true"));
        assertEquals(
                "window.__idNativeGamepad&&window.__idNativeGamepad(null)",
                GamepadBridge.toJsScript(null));

        String motionJson = GamepadBridge.toJsEventPayload(
                3, null, 0.25f, -0.5f, 0f, 0f, 0.8f, 0f, -0.8f, 0.9f, true, false, 999L);
        assertTrue(motionJson.contains("\"type\":\"motion\""));
        assertTrue(motionJson.contains("\"dpad\":{\"up\":false,\"down\":true,\"left\":true,\"right\":false}"));
        assertTrue(motionJson.contains("\"ltPressed\":true,\"rtPressed\":false"));
    }
}
