package today.developing.id.launchpad;

import android.view.InputDevice;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.webkit.WebView;

import java.util.Collections;
import java.util.HashMap;
import java.util.Locale;
import java.util.Map;

/**
 * Native Android gamepad/controller bridge forwarding normalized buttons, sticks,
 * triggers, and D-pad hat state to {@code window.__idNativeGamepad}.
 *
 * <p>Pure mapping, deadzone, normalization, and JSON serialization helpers have no
 * {@code org.json} or Android runtime dependency so they compile and test offline
 * under Java 8 ({@code minSdk = 26}).
 */
public final class GamepadBridge {
    /** Default radial/axial stick deadzone in {@code [0, MAX_DEADZONE]}. */
    public static final float DEFAULT_DEADZONE = 0.15f;
    /** Upper bound preventing division by zero when rescaling outside the deadzone. */
    public static final float MAX_DEADZONE = 0.95f;
    /** Minimum analog trigger threshold. */
    public static final float MIN_TRIGGER_THRESHOLD = 0.01f;
    /** Maximum analog trigger threshold. */
    public static final float MAX_TRIGGER_THRESHOLD = 0.99f;
    /** Default analog trigger threshold for digital {@code ltPressed}/{@code rtPressed}. */
    public static final float DEFAULT_TRIGGER_THRESHOLD = 0.25f;
    /** Hat axis threshold for converting analog D-pad hats to digital directions. */
    public static final float HAT_THRESHOLD = 0.5f;

    /** Logical JS dispatch hook name. */
    static final String JS_HOOK = "window.__idNativeGamepad";

    private static final String[] STANDARD_BUTTON_NAMES = {
            "a", "b", "x", "y",
            "lb", "rb", "lt", "rt",
            "l3", "r3",
            "start", "select", "mode",
            "up", "down", "left", "right"
    };

    private WebView webView;
    private float deadzone = DEFAULT_DEADZONE;
    private float triggerThreshold = DEFAULT_TRIGGER_THRESHOLD;
    private final Map<Integer, String> buttonOverrides = new HashMap<Integer, String>();
    private final Map<Integer, String> lastMotionState = new HashMap<Integer, String>();

    /** Creates a bridge instance for configuration or pure unit testing. */
    public GamepadBridge() {
        this(null);
    }

    /** Creates a bridge dispatching normalized events into the given {@link WebView}. */
    public GamepadBridge(WebView webView) {
        this.webView = webView;
    }

    /** Attaches or clears the target {@link WebView}. */
    public void setWebView(WebView webView) {
        if (this.webView != webView) {
            this.webView = webView;
            resetMotionCache();
        }
    }

    /** Returns true when a target {@link WebView} is currently attached. */
    public boolean hasWebView() {
        return webView != null;
    }

    /** Returns the number of controllers with cached motion payloads. */
    public int getCachedDeviceCount() {
        return lastMotionState.size();
    }

    /** Clears cached motion payloads so the next event re-emits the current stick state. */
    public void resetMotionCache() {
        lastMotionState.clear();
    }

    /** Evicts cached motion state for a single disconnected controller without affecting other devices. */
    public void clearDeviceMotionCache(int deviceId) {
        lastMotionState.remove(Integer.valueOf(deviceId));
    }

    /** Returns the active stick deadzone in {@code [0, MAX_DEADZONE]}. */
    public float getDeadzone() {
        return deadzone;
    }

    /** Sets the stick deadzone; non-finite values reset to {@link #DEFAULT_DEADZONE}. */
    public void setDeadzone(float deadzone) {
        float clamped = clampDeadzone(deadzone);
        if (clamped != this.deadzone) {
            this.deadzone = clamped;
            resetMotionCache();
        }
    }

    /** Returns the analog trigger pressed threshold in {@code [0.01, 0.99]}. */
    public float getTriggerThreshold() {
        return triggerThreshold;
    }

    /** Sets the analog trigger threshold; non-finite values reset to {@link #DEFAULT_TRIGGER_THRESHOLD}. */
    public void setTriggerThreshold(float threshold) {
        float clamped = clampTriggerThreshold(threshold);
        if (clamped != this.triggerThreshold) {
            this.triggerThreshold = clamped;
            resetMotionCache();
        }
    }

    /**
     * Overrides the logical button name emitted for an Android {@code KeyEvent} code.
     * Passing {@code null} or blank removes the override and restores the default mapping.
     */
    public void setButtonMapping(int keyCode, String logicalButton) {
        Integer key = Integer.valueOf(keyCode);
        if (logicalButton == null) {
            buttonOverrides.remove(key);
            return;
        }
        String trimmed = logicalButton.trim();
        if (trimmed.isEmpty()) {
            buttonOverrides.remove(key);
        } else {
            buttonOverrides.put(key, trimmed);
        }
    }

    /** Removes a custom button mapping override for {@code keyCode}. */
    public void clearButtonMapping(int keyCode) {
        buttonOverrides.remove(Integer.valueOf(keyCode));
    }

    /** Removes all custom button mapping overrides. */
    public void clearButtonMappings() {
        buttonOverrides.clear();
    }

    /** Returns an unmodifiable snapshot of current custom button mapping overrides. */
    public Map<Integer, String> getButtonMappings() {
        return Collections.unmodifiableMap(new HashMap<Integer, String>(buttonOverrides));
    }

    /** Returns true when {@code keyCode} currently has a custom logical button override. */
    public boolean hasButtonOverride(int keyCode) {
        return buttonOverrides.containsKey(Integer.valueOf(keyCode));
    }

    /** Resolves an Android key code using custom overrides first, then defaults. */
    public String resolveButton(int keyCode) {
        return mapKeyEventCode(keyCode, buttonOverrides);
    }

    /** Evaluates whether a normalized trigger value in {@code [0, 1]} counts as pressed. */
    public boolean isTriggerPressed(float normalizedTrigger) {
        return isFinite(normalizedTrigger) && normalizedTrigger >= triggerThreshold;
    }

    /** Returns {@code true} when a target {@link WebView} is currently attached. */
    public boolean hasWebView() {
        return webView != null;
    }

    /** Returns the number of controller device IDs currently tracked in the motion cache. */
    public int cachedMotionDeviceCount() {
        return lastMotionState.size();
    }

    /** Returns {@code true} when {@code keyCode} has a custom button override registered. */
    public boolean hasButtonMapping(int keyCode) {
        return buttonOverrides.containsKey(Integer.valueOf(keyCode));
    }

    /** Returns the number of active custom button mapping overrides. */
    public int buttonMappingCount() {
        return buttonOverrides.size();
    }

    /**
     * Returns {@code true} when {@code rawAxis} falls inside the active stick deadzone
     * (or is non-finite).
     */
    public boolean isInDeadzone(float rawAxis) {
        return !isFinite(rawAxis) || Math.abs(rawAxis) <= deadzone;
    }

    /** Handles a controller key event and forwards it to the WebView if mapped. */
    public boolean handleKeyEvent(KeyEvent event) {
        if (event == null || webView == null) return false;
        int action = event.getAction();
        if (action != KeyEvent.ACTION_DOWN && action != KeyEvent.ACTION_UP) return false;
        if (!isGamepadSource(event.getSource())) return false;
        String button = resolveButton(event.getKeyCode());
        if (button == null) return false;
        if (action == KeyEvent.ACTION_DOWN && event.getRepeatCount() > 0) return true;

        InputDevice device = event.getDevice();
        int deviceId = device != null ? device.getId() : event.getDeviceId();
        String deviceName = device != null ? device.getName() : null;
        String payload = toJsEventPayload(
                deviceId,
                deviceName,
                button,
                event.getKeyCode(),
                action == KeyEvent.ACTION_DOWN,
                event.getEventTime());
        dispatchJs(payload);
        return true;
    }

    /** Handles a controller analog motion event (sticks, triggers, D-pad hat). */
    public boolean handleMotionEvent(MotionEvent event) {
        if (event == null || webView == null) return false;
        if (event.getAction() != MotionEvent.ACTION_MOVE) return false;
        int source = event.getSource();
        if (!isMotionSource(source)) return false;

        InputDevice device = event.getDevice();
        int deviceId = device != null ? device.getId() : event.getDeviceId();
        String deviceName = device != null ? device.getName() : null;

        float lx = readSignedAxis(event, device, source, MotionEvent.AXIS_X, deadzone);
        float ly = readSignedAxis(event, device, source, MotionEvent.AXIS_Y, deadzone);
        float rxPrimary = readSignedAxis(event, device, source, MotionEvent.AXIS_Z, deadzone);
        float rxAlt = readSignedAxis(event, device, source, MotionEvent.AXIS_RX, deadzone);
        float ryPrimary = readSignedAxis(event, device, source, MotionEvent.AXIS_RZ, deadzone);
        float ryAlt = readSignedAxis(event, device, source, MotionEvent.AXIS_RY, deadzone);
        float rx = selectAxis(rxPrimary, rxAlt);
        float ry = selectAxis(ryPrimary, ryAlt);

        float ltPrimary = readTriggerAxis(event, device, source, MotionEvent.AXIS_LTRIGGER);
        float ltAlt = readTriggerAxis(event, device, source, MotionEvent.AXIS_BRAKE);
        float rtPrimary = readTriggerAxis(event, device, source, MotionEvent.AXIS_RTRIGGER);
        float rtAlt = readTriggerAxis(event, device, source, MotionEvent.AXIS_GAS);
        float lt = Math.max(ltPrimary, ltAlt);
        float rt = Math.max(rtPrimary, rtAlt);

        float hatX = normalizeHat(readRawSignedAxis(event, device, source, MotionEvent.AXIS_HAT_X));
        float hatY = normalizeHat(readRawSignedAxis(event, device, source, MotionEvent.AXIS_HAT_Y));

        boolean ltPressed = isTriggerPressed(lt);
        boolean rtPressed = isTriggerPressed(rt);

        String signature = formatFloat(lx) + "," + formatFloat(ly) + ","
                + formatFloat(rx) + "," + formatFloat(ry) + ","
                + formatFloat(lt) + "," + formatFloat(rt) + ","
                + formatFloat(hatX) + "," + formatFloat(hatY) + ","
                + ltPressed + "," + rtPressed;
        Integer key = Integer.valueOf(deviceId);
        if (signature.equals(lastMotionState.get(key))) return true;
        lastMotionState.put(key, signature);

        String payload = toJsEventPayload(
                deviceId, deviceName,
                lx, ly, rx, ry,
                lt, rt, hatX, hatY,
                ltPressed, rtPressed,
                event.getEventTime());
        dispatchJs(payload);
        return true;
    }

    private void dispatchJs(String jsonPayload) {
        WebView view = webView;
        if (view == null) return;
        try {
            view.evaluateJavascript(toJsScript(jsonPayload), null);
        } catch (RuntimeException ignored) {
            // Ignore teardown races if the WebView is being destroyed.
        }
    }

    private static float readSignedAxis(MotionEvent event, InputDevice device, int source, int axis, float deadzone) {
        float value = event.getAxisValue(axis);
        InputDevice.MotionRange range = device != null ? device.getMotionRange(axis, source) : null;
        if (range != null) {
            return normalizeAxis(value, range.getMin(), range.getMax(), deadzone);
        }
        return normalizeAxis(value, deadzone);
    }

    private static float readRawSignedAxis(MotionEvent event, InputDevice device, int source, int axis) {
        float value = event.getAxisValue(axis);
        InputDevice.MotionRange range = device != null ? device.getMotionRange(axis, source) : null;
        if (range != null) {
            return normalizeAxis(value, range.getMin(), range.getMax(), 0f);
        }
        return normalizeAxis(value, 0f);
    }

    private static float readTriggerAxis(MotionEvent event, InputDevice device, int source, int axis) {
        float value = event.getAxisValue(axis);
        InputDevice.MotionRange range = device != null ? device.getMotionRange(axis, source) : null;
        if (range != null) {
            return normalizeTrigger(value, range.getMin(), range.getMax());
        }
        return normalizeTrigger(value, 0f, 1f);
    }

    /** Returns true if an Android {@code InputDevice} source represents a gamepad, joystick, or D-pad. */
    public static boolean isGamepadSource(int source) {
        return (source & InputDevice.SOURCE_GAMEPAD) == InputDevice.SOURCE_GAMEPAD
                || (source & InputDevice.SOURCE_JOYSTICK) == InputDevice.SOURCE_JOYSTICK
                || (source & InputDevice.SOURCE_DPAD) == InputDevice.SOURCE_DPAD;
    }

    /** Returns true if a generic motion source carries joystick or D-pad hat axes. */
    public static boolean isMotionSource(int source) {
        return (source & InputDevice.SOURCE_JOYSTICK) == InputDevice.SOURCE_JOYSTICK
                || (source & InputDevice.SOURCE_DPAD) == InputDevice.SOURCE_DPAD;
    }

    /** Clamps a deadzone into {@code [0, MAX_DEADZONE]}; non-finite values return {@link #DEFAULT_DEADZONE}. */
    public static float clampDeadzone(float deadzone) {
        if (!isFinite(deadzone)) return DEFAULT_DEADZONE;
        if (deadzone < 0f) return 0f;
        if (deadzone > MAX_DEADZONE) return MAX_DEADZONE;
        return deadzone;
    }

    /** Clamps a trigger threshold into {@code [MIN_TRIGGER_THRESHOLD, MAX_TRIGGER_THRESHOLD]}; non-finite values return {@link #DEFAULT_TRIGGER_THRESHOLD}. */
    public static float clampTriggerThreshold(float threshold) {
        if (!isFinite(threshold)) return DEFAULT_TRIGGER_THRESHOLD;
        if (threshold < MIN_TRIGGER_THRESHOLD) return MIN_TRIGGER_THRESHOLD;
        if (threshold > MAX_TRIGGER_THRESHOLD) return MAX_TRIGGER_THRESHOLD;
        return threshold;
    }

    /** Returns a fresh copy of the 17 standard logical button names emitted by default mappings. */
    public static String[] defaultButtonNames() {
        return STANDARD_BUTTON_NAMES.clone();
    }

    /** Returns true when {@code name} is one of the 17 standard logical button names. */
    public static boolean isStandardButtonName(String name) {
        if (name == null) return false;
        for (int i = 0; i < STANDARD_BUTTON_NAMES.length; i++) {
            if (STANDARD_BUTTON_NAMES[i].equals(name)) return true;
        }
        return false;
    }

    /**
     * Applies a symmetric deadzone to an axis value in {@code [-1, 1]}, smoothly
     * rescaling values outside the deadzone back to {@code (0, 1]} with sign preserved.
     */
    public static float applyDeadzone(float value, float deadzone) {
        if (!isFinite(value)) return 0f;
        float dz = clampDeadzone(deadzone);
        float clamped = clamp(value, -1f, 1f);
        float abs = Math.abs(clamped);
        if (abs <= dz) return 0f;
        float scaled = (abs - dz) / (1f - dz);
        float result = clamped < 0f ? -scaled : scaled;
        return clamp(result, -1f, 1f);
    }

    /**
     * Applies a 2D radial deadzone to a stick pair in {@code [-1, 1] x [-1, 1]},
     * clamping magnitude to the unit circle and smoothly rescaling outside the deadzone.
     */
    public static float[] applyRadialDeadzone(float x, float y, float deadzone) {
        if (!isFinite(x) || !isFinite(y)) return new float[]{0f, 0f};
        float dz = clampDeadzone(deadzone);
        float cx = clamp(x, -1f, 1f);
        float cy = clamp(y, -1f, 1f);
        double mag = Math.hypot(cx, cy);
        if (mag <= dz || mag <= 0.0) return new float[]{0f, 0f};
        double clampedMag = Math.min(mag, 1.0);
        double scaledMag = (clampedMag - dz) / (1.0 - dz);
        double scale = scaledMag / mag;
        return new float[]{
                clamp((float) (cx * scale), -1f, 1f),
                clamp((float) (cy * scale), -1f, 1f)
        };
    }

    /** Normalizes a bipolar axis assumed to span {@code [-1, 1]} with deadzone clamping. */
    public static float normalizeAxis(float value, float deadzone) {
        return applyDeadzone(value, deadzone);
    }

    /**
     * Normalizes an axis value from an arbitrary {@code [min, max]} range:
     * unipolar ranges ({@code min >= 0}) map to {@code [0, 1]};
     * bipolar ranges map to {@code [-1, 1]}. Applies deadzone rescaling.
     */
    public static float normalizeAxis(float value, float min, float max, float deadzone) {
        if (!isFinite(value) || !isFinite(min) || !isFinite(max) || max <= min) return 0f;
        float clamped = clamp(value, min, max);
        float ratio = (clamped - min) / (max - min);
        if (min >= 0f) {
            return applyDeadzone(ratio, deadzone);
        }
        return applyDeadzone(ratio * 2f - 1f, deadzone);
    }

    /** Normalizes an analog trigger value from {@code [min, max]} into {@code [0, 1]}. */
    public static float normalizeTrigger(float value, float min, float max) {
        if (!isFinite(value) || !isFinite(min) || !isFinite(max) || max <= min) return 0f;
        float clamped = clamp(value, min, max);
        return clamp((clamped - min) / (max - min), 0f, 1f);
    }

    /** Quantizes an analog D-pad hat axis into {@code -1}, {@code 0}, or {@code 1}. */
    public static float normalizeHat(float value) {
        if (!isFinite(value)) return 0f;
        if (value <= -HAT_THRESHOLD) return -1f;
        if (value >= HAT_THRESHOLD) return 1f;
        return 0f;
    }

    /** Selects the dominant axis between primary (e.g. {@code AXIS_Z}) and alternate (e.g. {@code AXIS_RX}). */
    public static float selectAxis(float primary, float fallback) {
        float p = isFinite(primary) ? primary : 0f;
        float f = isFinite(fallback) ? fallback : 0f;
        return Math.abs(p) >= Math.abs(f) ? p : f;
    }

    /** Maps standard Android {@code KeyEvent} controller codes to logical button names. */
    public static String mapKeyEventCode(int keyCode) {
        switch (keyCode) {
            case KeyEvent.KEYCODE_BUTTON_A: return "a";
            case KeyEvent.KEYCODE_BUTTON_B: return "b";
            case KeyEvent.KEYCODE_BUTTON_X: return "x";
            case KeyEvent.KEYCODE_BUTTON_Y: return "y";
            case KeyEvent.KEYCODE_BUTTON_L1: return "lb";
            case KeyEvent.KEYCODE_BUTTON_R1: return "rb";
            case KeyEvent.KEYCODE_BUTTON_L2: return "lt";
            case KeyEvent.KEYCODE_BUTTON_R2: return "rt";
            case KeyEvent.KEYCODE_BUTTON_THUMBL: return "l3";
            case KeyEvent.KEYCODE_BUTTON_THUMBR: return "r3";
            case KeyEvent.KEYCODE_BUTTON_START: return "start";
            case KeyEvent.KEYCODE_BUTTON_SELECT: return "select";
            case KeyEvent.KEYCODE_BUTTON_MODE: return "mode";
            case KeyEvent.KEYCODE_DPAD_UP: return "up";
            case KeyEvent.KEYCODE_DPAD_DOWN: return "down";
            case KeyEvent.KEYCODE_DPAD_LEFT: return "left";
            case KeyEvent.KEYCODE_DPAD_RIGHT: return "right";
            default: return null;
        }
    }

    /** Maps an Android key code checking optional override bindings before defaults. */
    public static String mapKeyEventCode(int keyCode, Map<Integer, String> overrides) {
        if (overrides != null) {
            String custom = overrides.get(Integer.valueOf(keyCode));
            if (custom != null && !custom.trim().isEmpty()) return custom.trim();
        }
        return mapKeyEventCode(keyCode);
    }

    /** Builds a JSON event payload for a digital gamepad button press or release. */
    public static String toJsEventPayload(
            int deviceId,
            String deviceName,
            String button,
            int keyCode,
            boolean pressed,
            long timestampMs) {
        StringBuilder sb = new StringBuilder(160);
        sb.append("{\"type\":\"button\",\"deviceId\":").append(deviceId);
        sb.append(",\"device\":").append(quoteJson(deviceName == null ? "" : deviceName));
        sb.append(",\"button\":").append(quoteJson(button));
        sb.append(",\"keyCode\":").append(keyCode);
        sb.append(",\"pressed\":").append(pressed);
        sb.append(",\"timestamp\":").append(timestampMs);
        sb.append('}');
        return sb.toString();
    }

    /** Builds a JSON event payload for normalized analog sticks, triggers, and D-pad hat state. */
    public static String toJsEventPayload(
            int deviceId,
            String deviceName,
            float lx,
            float ly,
            float rx,
            float ry,
            float lt,
            float rt,
            float hatX,
            float hatY,
            boolean ltPressed,
            boolean rtPressed,
            long timestampMs) {
        float hX = normalizeHat(hatX);
        float hY = normalizeHat(hatY);
        StringBuilder sb = new StringBuilder(288);
        sb.append("{\"type\":\"motion\",\"deviceId\":").append(deviceId);
        sb.append(",\"device\":").append(quoteJson(deviceName == null ? "" : deviceName));
        sb.append(",\"lx\":").append(formatFloat(lx));
        sb.append(",\"ly\":").append(formatFloat(ly));
        sb.append(",\"rx\":").append(formatFloat(rx));
        sb.append(",\"ry\":").append(formatFloat(ry));
        sb.append(",\"lt\":").append(formatFloat(lt));
        sb.append(",\"rt\":").append(formatFloat(rt));
        sb.append(",\"hatX\":").append(formatFloat(hX));
        sb.append(",\"hatY\":").append(formatFloat(hY));
        sb.append(",\"dpad\":{\"up\":").append(hY < 0f);
        sb.append(",\"down\":").append(hY > 0f);
        sb.append(",\"left\":").append(hX < 0f);
        sb.append(",\"right\":").append(hX > 0f).append('}');
        sb.append(",\"ltPressed\":").append(ltPressed);
        sb.append(",\"rtPressed\":").append(rtPressed);
        sb.append(",\"timestamp\":").append(timestampMs);
        sb.append('}');
        return sb.toString();
    }

    /** Wraps a JSON payload in the WebView dispatch expression. */
    public static String toJsScript(String jsonPayload) {
        return JS_HOOK + "&&" + JS_HOOK + "(" + (jsonPayload == null ? "null" : jsonPayload) + ")";
    }

    /** Quotes and escapes a string as a JSON literal safe for inline JavaScript evaluation. */
    public static String quoteJson(String value) {
        if (value == null) return "null";
        return "\"" + escapeJson(value) + "\"";
    }

    /** Escapes JSON special characters, control characters, and JS line separators. */
    public static String escapeJson(String value) {
        if (value == null) return "";
        StringBuilder out = new StringBuilder(value.length() + 8);
        for (int i = 0; i < value.length(); i++) {
            char c = value.charAt(i);
            switch (c) {
                case '"': out.append("\\\""); break;
                case '\\': out.append("\\\\"); break;
                case '\b': out.append("\\b"); break;
                case '\f': out.append("\\f"); break;
                case '\n': out.append("\\n"); break;
                case '\r': out.append("\\r"); break;
                case '\t': out.append("\\t"); break;
                case '\u2028': out.append("\\u2028"); break;
                case '\u2029': out.append("\\u2029"); break;
                default:
                    if (c < 0x20) {
                        out.append("\\u00");
                        String hex = Integer.toHexString(c);
                        if (hex.length() == 1) out.append('0');
                        out.append(hex);
                    } else {
                        out.append(c);
                    }
                    break;
            }
        }
        return out.toString();
    }

    /** Formats a float compactly with US decimal separator, normalizing NaN/Infinity/-0 to {@code "0"}. */
    public static String formatFloat(float value) {
        if (!isFinite(value) || Math.abs(value) < 0.00005f) return "0";
        String formatted = String.format(Locale.US, "%.4f", Float.valueOf(value));
        int end = formatted.length();
        while (end > 0 && formatted.charAt(end - 1) == '0') end--;
        if (end > 0 && formatted.charAt(end - 1) == '.') end--;
        String trimmed = formatted.substring(0, end);
        return "-0".equals(trimmed) || trimmed.isEmpty() ? "0" : trimmed;
    }

    private static boolean isFinite(float value) {
        return !Float.isNaN(value) && !Float.isInfinite(value);
    }

    private static float clamp(float value, float min, float max) {
        if (value < min) return min;
        if (value > max) return max;
        return value;
    }
}
