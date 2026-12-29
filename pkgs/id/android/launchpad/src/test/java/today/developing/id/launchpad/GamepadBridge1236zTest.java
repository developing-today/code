package today.developing.id.launchpad;

import org.junit.Test;

import java.util.Map;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

public final class GamepadBridge1236zTest {

    @Test
    public void defaultButtonNamesReturnsDefensiveCopyOf17StandardNames() {
        String[] names = GamepadBridge.defaultButtonNames();
        assertEquals(17, names.length);
        for (String name : names) {
            assertTrue(GamepadBridge.isStandardButtonName(name));
        }
        names[0] = "mutated";
        assertEquals("a", GamepadBridge.defaultButtonNames()[0]);
        assertFalse(GamepadBridge.isStandardButtonName("mutated"));
        assertFalse(GamepadBridge.isStandardButtonName(null));
    }

    @Test
    public void deadzoneAndTriggerThresholdClampingHandleEdgeAndNonFiniteInputs() {
        assertEquals(GamepadBridge.DEFAULT_DEADZONE, GamepadBridge.clampDeadzone(Float.NaN), 1e-6f);
        assertEquals(0f, GamepadBridge.clampDeadzone(-0.2f), 1e-6f);
        assertEquals(GamepadBridge.MAX_DEADZONE, GamepadBridge.clampDeadzone(1.5f), 1e-6f);

        assertEquals(GamepadBridge.DEFAULT_TRIGGER_THRESHOLD,
                GamepadBridge.clampTriggerThreshold(Float.POSITIVE_INFINITY), 1e-6f);
        assertEquals(GamepadBridge.MIN_TRIGGER_THRESHOLD,
                GamepadBridge.clampTriggerThreshold(0f), 1e-6f);
        assertEquals(GamepadBridge.MAX_TRIGGER_THRESHOLD,
                GamepadBridge.clampTriggerThreshold(2f), 1e-6f);

        assertEquals(0f, GamepadBridge.applyDeadzone(0.15f, 0.15f), 1e-6f);
        assertEquals(0f, GamepadBridge.applyDeadzone(Float.NaN, 0.15f), 1e-6f);
        assertEquals(1f, GamepadBridge.applyDeadzone(1.5f, 0.2f), 1e-6f);
        assertEquals(-0.5f, GamepadBridge.applyDeadzone(-0.6f, 0.2f), 1e-5f);

        float[] zero = GamepadBridge.applyRadialDeadzone(0.1f, 0.1f, 0.2f);
        assertEquals(0f, zero[0], 1e-6f);
        assertEquals(0f, zero[1], 1e-6f);

        float[] unit = GamepadBridge.applyRadialDeadzone(1f, 1f, 0.2f);
        double mag = Math.hypot(unit[0], unit[1]);
        assertEquals(1.0, mag, 1e-5);
    }

    @Test
    public void axisTriggerHatAndSelectAxisNormalizeDeterministically() {
        assertEquals(0f, GamepadBridge.normalizeAxis(5f, 10f, 10f, 0f), 1e-6f);
        assertEquals(0.5f, GamepadBridge.normalizeAxis(50f, 0f, 100f, 0f), 1e-6f);
        assertEquals(0f, GamepadBridge.normalizeAxis(0f, -100f, 100f, 0.1f), 1e-6f);
        assertEquals(1f, GamepadBridge.normalizeTrigger(255f, 0f, 255f), 1e-6f);
        assertEquals(0f, GamepadBridge.normalizeTrigger(Float.NaN, 0f, 1f), 1e-6f);

        assertEquals(-1f, GamepadBridge.normalizeHat(-0.5f), 1e-6f);
        assertEquals(0f, GamepadBridge.normalizeHat(0.49f), 1e-6f);
        assertEquals(1f, GamepadBridge.normalizeHat(0.5f), 1e-6f);
        assertEquals(0f, GamepadBridge.normalizeHat(Float.NaN), 1e-6f);

        assertEquals(-0.8f, GamepadBridge.selectAxis(0.3f, -0.8f), 1e-6f);
        assertEquals(0.4f, GamepadBridge.selectAxis(0.4f, -0.4f), 1e-6f);
    }

    @Test
    public void instanceButtonOverridesDeadzoneAndJsonEscapingAreSafe() {
        GamepadBridge bridge = new GamepadBridge();
        assertFalse(bridge.hasWebView());
        assertEquals(0, bridge.getCachedDeviceCount());
        assertEquals(0, bridge.cachedMotionDeviceCount());
        assertTrue(bridge.isInDeadzone(0.10f));
        assertFalse(bridge.isInDeadzone(0.50f));
        assertTrue(bridge.isTriggerPressed(0.25f));
        assertFalse(bridge.isTriggerPressed(Float.NaN));

        bridge.setButtonMapping(96, "  jump  ");
        assertTrue(bridge.hasButtonOverride(96));
        assertTrue(bridge.hasButtonMapping(96));
        assertEquals(1, bridge.buttonMappingCount());
        assertEquals("jump", bridge.resolveButton(96));

        Map<Integer, String> snapshot = bridge.getButtonMappings();
        try {
            snapshot.put(99, "bad");
            fail("getButtonMappings() must be unmodifiable");
        } catch (UnsupportedOperationException expected) {
            // Expected unmodifiable snapshot.
        }
        bridge.setButtonMapping(96, "   ");
        assertEquals(0, bridge.buttonMappingCount());

        assertEquals("null", GamepadBridge.quoteJson(null));
        assertEquals("a\\\"b\\\\c\\n\\u2028\\u2029\\u0007",
                GamepadBridge.escapeJson("a\"b\\c\n\u2028\u2029\u0007"));
        assertEquals("0", GamepadBridge.formatFloat(-0.0f));
        assertEquals("0", GamepadBridge.formatFloat(Float.NaN));
        assertEquals("0.25", GamepadBridge.formatFloat(0.2500f));

        String script = GamepadBridge.toJsScript(
                GamepadBridge.toJsEventPayload(7, "Pad", "a", 96, true, 1234L));
        assertTrue(script.startsWith("window.__idNativeGamepad&&window.__idNativeGamepad({"));
        assertTrue(script.contains("\"type\":\"button\""));
        assertTrue(script.contains("\"pressed\":true"));
    }
}
