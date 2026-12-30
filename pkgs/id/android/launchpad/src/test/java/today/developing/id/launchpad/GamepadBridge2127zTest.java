package today.developing.id.launchpad;

import org.junit.Test;

import java.util.Collections;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/**
 * Pure-JVM unit tests for {@link GamepadBridge} deadzone math, trigger thresholds,
 * custom button mapping overrides, and JSON payload formatting.
 */
public final class GamepadBridge2127zTest {
    @Test
    public void deadzoneAndTriggerThresholdClampAndRejectNonFiniteInputs() {
        assertEquals(GamepadBridge.DEFAULT_DEADZONE, GamepadBridge.clampDeadzone(Float.NaN), 1e-6f);
        assertEquals(GamepadBridge.DEFAULT_DEADZONE, GamepadBridge.clampDeadzone(Float.POSITIVE_INFINITY), 1e-6f);
        assertEquals(0f, GamepadBridge.clampDeadzone(-0.5f), 1e-6f);
        assertEquals(GamepadBridge.MAX_DEADZONE, GamepadBridge.clampDeadzone(1.5f), 1e-6f);
        assertEquals(0.25f, GamepadBridge.clampDeadzone(0.25f), 1e-6f);

        assertEquals(GamepadBridge.DEFAULT_TRIGGER_THRESHOLD,
                GamepadBridge.clampTriggerThreshold(Float.NaN), 1e-6f);
        assertEquals(0.01f, GamepadBridge.clampTriggerThreshold(0f), 1e-6f);
        assertEquals(0.99f, GamepadBridge.clampTriggerThreshold(2f), 1e-6f);
        assertEquals(0.4f, GamepadBridge.clampTriggerThreshold(0.4f), 1e-6f);
    }

    @Test
    public void axialAndRadialDeadzoneRescaleSmoothlyAndPreserveSign() {
        assertEquals(0f, GamepadBridge.applyDeadzone(0.10f, 0.20f), 1e-6f);
        assertEquals(0f, GamepadBridge.applyDeadzone(-0.20f, 0.20f), 1e-6f);
        assertEquals(0f, GamepadBridge.applyDeadzone(Float.NaN, 0.20f), 1e-6f);
        assertEquals(0.5f, GamepadBridge.applyDeadzone(0.60f, 0.20f), 1e-5f);
        assertEquals(-1f, GamepadBridge.applyDeadzone(-1.5f, 0.20f), 1e-5f);

        float[] inside = GamepadBridge.applyRadialDeadzone(0.1f, 0.1f, 0.2f);
        assertEquals(0f, inside[0], 1e-6f);
        assertEquals(0f, inside[1], 1e-6f);

        float[] unit = GamepadBridge.applyRadialDeadzone(1f, 0f, 0.2f);
        assertEquals(1f, unit[0], 1e-5f);
        assertEquals(0f, unit[1], 1e-5f);

        float[] bad = GamepadBridge.applyRadialDeadzone(Float.NaN, 0.5f, 0.2f);
        assertEquals(0f, bad[0], 1e-6f);
        assertEquals(0f, bad[1], 1e-6f);
    }

    @Test
    public void normalizeAxisTriggerHatAndSelectAxisHandleRangesAndDominance() {
        assertEquals(0f, GamepadBridge.normalizeAxis(0.5f, 1f, 1f, 0.1f), 1e-6f);
        assertEquals(1f, GamepadBridge.normalizeAxis(255f, 0f, 255f, 0.1f), 1e-5f);
        assertEquals(-1f, GamepadBridge.normalizeAxis(-100f, -100f, 100f, 0.1f), 1e-5f);
        assertEquals(0f, GamepadBridge.normalizeAxis(0f, -100f, 100f, 0.1f), 1e-5f);

        assertEquals(0.5f, GamepadBridge.normalizeTrigger(127.5f, 0f, 255f), 1e-5f);
        assertEquals(0f, GamepadBridge.normalizeTrigger(Float.NaN, 0f, 1f), 1e-6f);
        assertEquals(1f, GamepadBridge.normalizeTrigger(2f, 0f, 1f), 1e-6f);

        assertEquals(-1f, GamepadBridge.normalizeHat(-0.5f), 1e-6f);
        assertEquals(0f, GamepadBridge.normalizeHat(0.49f), 1e-6f);
        assertEquals(1f, GamepadBridge.normalizeHat(0.8f), 1e-6f);
        assertEquals(0f, GamepadBridge.normalizeHat(Float.NaN), 1e-6f);

        assertEquals(-0.8f, GamepadBridge.selectAxis(0.3f, -0.8f), 1e-6f);
        assertEquals(0.6f, GamepadBridge.selectAxis(0.6f, -0.6f), 1e-6f);
        assertEquals(0.4f, GamepadBridge.selectAxis(Float.NaN, 0.4f), 1e-6f);
    }

    @Test
    public void instanceConfigurationAndButtonOverridesWorkWithoutWebView() {
        GamepadBridge bridge = new GamepadBridge();
        assertFalse(bridge.hasWebView());
        assertEquals(0, bridge.cachedMotionDeviceCount());
        assertEquals(0, bridge.buttonMappingCount());
        assertTrue(bridge.isInDeadzone(0.10f));
        assertTrue(bridge.isInDeadzone(Float.NaN));
        assertFalse(bridge.isInDeadzone(0.50f));

        bridge.setDeadzone(0.30f);
        assertEquals(0.30f, bridge.getDeadzone(), 1e-6f);
        assertTrue(bridge.isInDeadzone(0.25f));

        bridge.setTriggerThreshold(0.60f);
        assertFalse(bridge.isTriggerPressed(0.59f));
        assertTrue(bridge.isTriggerPressed(0.60f));
        assertFalse(bridge.isTriggerPressed(Float.NaN));

        bridge.setButtonMapping(999, "  jump  ");
        assertTrue(bridge.hasButtonMapping(999));
        assertEquals(1, bridge.buttonMappingCount());
        assertEquals("jump", bridge.resolveButton(999));
        assertEquals("jump", GamepadBridge.mapKeyEventCode(999, Collections.singletonMap(999, "jump")));

        bridge.setButtonMapping(999, "   ");
        assertFalse(bridge.hasButtonMapping(999));
        assertNull(bridge.resolveButton(999));
    }

    @Test
    public void jsonPayloadEscapingAndFloatFormattingProduceCleanJsDispatch() {
        assertEquals("0", GamepadBridge.formatFloat(Float.NaN));
        assertEquals("0", GamepadBridge.formatFloat(Float.NEGATIVE_INFINITY));
        assertEquals("0", GamepadBridge.formatFloat(-0.00001f));
        assertEquals("0.25", GamepadBridge.formatFloat(0.2500f));
        assertEquals("-1", GamepadBridge.formatFloat(-1.0000f));

        String escaped = GamepadBridge.escapeJson("A\"B\\C\n\u2028\u2029\u0007");
        assertEquals("A\\\"B\\\\C\\n\\u2028\\u2029\\u0007", escaped);
        assertEquals("null", GamepadBridge.quoteJson(null));

        String btnPayload = GamepadBridge.toJsEventPayload(4, "Pad \"1\"", "a", 96, true, 1234L);
        assertTrue(btnPayload.contains("\"type\":\"button\""));
        assertTrue(btnPayload.contains("\"device\":\"Pad \\\"1\\\"\""));
        assertTrue(btnPayload.contains("\"pressed\":true"));

        String motionPayload = GamepadBridge.toJsEventPayload(
                4, null, 0.5f, -0.25f, 0f, 0f, 0.75f, 0f, -1f, 1f, true, false, 5678L);
        assertTrue(motionPayload.contains("\"type\":\"motion\""));
        assertTrue(motionPayload.contains("\"dpad\":{\"up\":false,\"down\":true,\"left\":true,\"right\":false}"));
        assertTrue(motionPayload.contains("\"ltPressed\":true,\"rtPressed\":false"));

        assertEquals("window.__idNativeGamepad&&window.__idNativeGamepad(null)", GamepadBridge.toJsScript(null));
        assertEquals("window.__idNativeGamepad&&window.__idNativeGamepad(" + btnPayload + ")",
                GamepadBridge.toJsScript(btnPayload));
    }
}
