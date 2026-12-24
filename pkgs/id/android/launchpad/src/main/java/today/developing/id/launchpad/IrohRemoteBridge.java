package today.developing.id.launchpad;

import android.app.Activity;
import android.net.Uri;
import android.webkit.WebMessage;
import android.webkit.WebMessagePort;
import android.webkit.WebView;

import org.developingtoday.id.NativeBridge;
import org.json.JSONException;
import org.json.JSONObject;

import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Collections;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Set;
import java.util.regex.Pattern;

/**
 * Origin-scoped {@code WebMessagePort} bridge ({@code id.iroh/v1}) connecting hosted first-party
 * Launchpad pages to the native Rust {@code id-android-remote} JNI client when bundled, with
 * deterministic fallback metadata directing callers to the relay transport when unavailable.
 */
final class IrohRemoteBridge {
    static final String PROTOCOL = "id.iroh/v1";
    static final int MAX_SESSIONS = 4;
    static final int MAX_MESSAGE_CHARS = 8192;
    static final int MAX_FIELD_CHARS = 512;
    static final int MAX_TEXT_BYTES = 4096;

    private static final Pattern FALLBACK_ID_URI =
            Pattern.compile("^id://[a-zA-Z0-9][a-zA-Z0-9._:-]{0,127}(?:/[a-zA-Z0-9._~:/?#\\[\\]@!$&'()*+,;=%-]*)?$");

    interface Transport {
        boolean isAvailable();
        long start(String address, String world, String capability);
        String snapshot(long sessionId);
        void stop(long sessionId);
        String validateIdUri(String candidate);
        boolean touch(long sessionId, int action, int pointerId, int x, int y);
        boolean fling(long sessionId, int x, int y, double vx, double vy);
        boolean text(long sessionId, String text);
        boolean key(long sessionId, int key);
        boolean resize(long sessionId, double widthPx, double heightPx, double cellWidthPx, double cellHeightPx);
    }

    private static final class NativeTransport implements Transport {
        private final NativeBridge bridge = NativeBridge.isAvailable() ? new NativeBridge() : null;

        @Override public boolean isAvailable() {
            return bridge != null && NativeBridge.isAvailable();
        }

        @Override public long start(String address, String world, String capability) {
            return bridge == null ? 0L : bridge.nativeStart(address, world, capability);
        }

        @Override public String snapshot(long sessionId) {
            return bridge == null ? null : bridge.nativeSnapshot(sessionId);
        }

        @Override public void stop(long sessionId) {
            if (bridge != null) bridge.nativeStop(sessionId);
        }

        @Override public String validateIdUri(String candidate) {
            return bridge == null ? null : bridge.nativeValidateIdUri(candidate);
        }

        @Override public boolean touch(long sessionId, int action, int pointerId, int x, int y) {
            return bridge != null && bridge.nativeTouch(sessionId, action, pointerId, x, y);
        }

        @Override public boolean fling(long sessionId, int x, int y, double vx, double vy) {
            return bridge != null && bridge.nativeFling(sessionId, x, y, vx, vy);
        }

        @Override public boolean text(long sessionId, String text) {
            return bridge != null && bridge.nativeText(sessionId, text);
        }

        @Override public boolean key(long sessionId, int key) {
            return bridge != null && bridge.nativeKey(sessionId, key);
        }

        @Override public boolean resize(
                long sessionId,
                double widthPx,
                double heightPx,
                double cellWidthPx,
                double cellHeightPx) {
            return bridge != null
                    && bridge.nativeResize(sessionId, widthPx, heightPx, cellWidthPx, cellHeightPx);
        }
    }

    private final Activity activity;
    private final Transport transport;
    private final Set<Long> activeSessions = Collections.synchronizedSet(new LinkedHashSet<>());
    private WebMessagePort port;
    private String boundOrigin;

    IrohRemoteBridge(Activity activity) {
        this(activity, new NativeTransport());
    }

    IrohRemoteBridge(Activity activity, Transport transport) {
        this.activity = activity;
        this.transport = transport;
    }

    void attach(WebView view, String url) {
        if (view == null || transport == null || url == null || port != null) return;
        String targetOrigin = resolveOrigin(url);
        if (targetOrigin == null) return;
        try {
            WebMessagePort[] pair = view.createWebMessageChannel();
            if (pair == null || pair.length < 2 || pair[0] == null || pair[1] == null) return;
            port = pair[0];
            boundOrigin = targetOrigin;
            port.setWebMessageCallback(new WebMessagePort.WebMessageCallback() {
                @Override public void onMessage(WebMessagePort sender, WebMessage message) {
                    if (pair[0] != port || message == null) return;
                    JSONObject reply = handleMessage(message.getData());
                    if (reply != null) post(reply);
                }
            });
            view.postWebMessage(new WebMessage(PROTOCOL, new WebMessagePort[]{pair[1]}),
                    Uri.parse(targetOrigin));
            post(helloMessage(boundOrigin));
        } catch (RuntimeException unsupported) {
            detach();
        }
    }

    static String resolveOrigin(String url) {
        if (url == null) return null;
        if (HostedLinks.page(url) && !HostedLinks.handoff(url)) return Catalog.ORIGIN;
        return null;
    }

    static String validateFallbackUri(String candidate) {
        if (candidate == null) return null;
        String trimmed = candidate.trim();
        if (trimmed.isEmpty() || trimmed.length() > MAX_FIELD_CHARS) return null;
        if (!FALLBACK_ID_URI.matcher(trimmed).matches()) return null;
        return trimmed;
    }

    boolean isAttached() {
        return port != null;
    }

    String boundOrigin() {
        return boundOrigin;
    }

    int activeSessionCount() {
        return activeSessions.size();
    }

    void detach() {
        stopAll();
        WebMessagePort old = port;
        port = null;
        boundOrigin = null;
        if (old != null) {
            try { old.close(); } catch (RuntimeException ignored) {}
        }
    }

    void stopAll() {
        List<Long> toStop;
        synchronized (activeSessions) {
            toStop = new ArrayList<>(activeSessions);
            activeSessions.clear();
        }
        if (transport == null) return;
        for (Long id : toStop) {
            try {
                transport.stop(id);
            } catch (RuntimeException ignored) {}
        }
    }

    JSONObject helloMessage(String origin) {
        boolean available = transport != null && transport.isAvailable();
        try {
            return new JSONObject()
                    .put("type", "hello")
                    .put("protocol", PROTOCOL)
                    .put("nativeAvailable", available)
                    .put("transport", available ? "iroh-jni" : "relay")
                    .put("origin", origin == null ? JSONObject.NULL : origin);
        } catch (JSONException impossible) {
            return null;
        }
    }

    JSONObject handleMessage(String raw) {
        if (raw == null || raw.isEmpty() || raw.length() > MAX_MESSAGE_CHARS) {
            return error("invalid_message");
        }
        final JSONObject msg;
        try {
            msg = new JSONObject(raw);
        } catch (JSONException badJson) {
            return error("invalid_json");
        }
        String type = msg.optString("type", "");
        boolean available = transport != null && transport.isAvailable();
        try {
            return switch (type) {
                case "status" -> new JSONObject()
                        .put("type", "status")
                        .put("nativeAvailable", available)
                        .put("transport", available ? "iroh-jni" : "relay")
                        .put("activeSessions", activeSessions.size())
                        .put("maxSessions", MAX_SESSIONS);
                case "validateUri" -> handleValidateUri(msg, available);
                case "start" -> handleStart(msg, available);
                case "snapshot" -> handleSnapshot(msg, available);
                case "touch" -> handleTouch(msg, available);
                case "fling" -> handleFling(msg, available);
                case "text" -> handleText(msg, available);
                case "key" -> handleKey(msg, available);
                case "resize" -> handleResize(msg, available);
                case "stop" -> handleStop(msg, available);
                default -> error("unknown_type");
            };
        } catch (JSONException failed) {
            return error("encode_failed");
        } catch (RuntimeException failed) {
            return error("transport_failed");
        }
    }

    private JSONObject handleValidateUri(JSONObject msg, boolean available) throws JSONException {
        String candidate = msg.optString("uri", "");
        if (candidate.isEmpty() || candidate.length() > MAX_FIELD_CHARS) {
            return new JSONObject()
                    .put("type", "validateUri")
                    .put("valid", false)
                    .put("canonical", JSONObject.NULL)
                    .put("source", available ? "iroh-jni" : "fallback");
        }
        String canonical = available ? transport.validateIdUri(candidate) : validateFallbackUri(candidate);
        return new JSONObject()
                .put("type", "validateUri")
                .put("valid", canonical != null)
                .put("canonical", canonical == null ? JSONObject.NULL : canonical)
                .put("source", available ? "iroh-jni" : "fallback");
    }

    private JSONObject handleStart(JSONObject msg, boolean available) throws JSONException {
        if (!available) {
            return error("native_unavailable").put("fallback", "relay");
        }
        String address = msg.optString("address", "").trim();
        String world = msg.optString("world", "");
        String capability = msg.optString("capability", "");
        if (address.isEmpty() || address.length() > MAX_FIELD_CHARS
                || world.length() > MAX_FIELD_CHARS
                || capability.isEmpty() || capability.length() > MAX_FIELD_CHARS) {
            return error("invalid_start");
        }
        long sessionId;
        synchronized (activeSessions) {
            if (activeSessions.size() >= MAX_SESSIONS) {
                return error("session_limit");
            }
            sessionId = transport.start(address, world, capability);
            if (sessionId <= 0L) {
                return error("start_failed").put("fallback", "relay");
            }
            if (!activeSessions.add(sessionId)) {
                return error("duplicate_session");
            }
        }
        return new JSONObject()
                .put("type", "started")
                .put("sessionId", sessionId)
                .put("transport", "iroh-jni");
    }

    private JSONObject handleSnapshot(JSONObject msg, boolean available) throws JSONException {
        long sessionId = msg.optLong("sessionId", 0L);
        if (!available || !activeSessions.contains(sessionId)) {
            return error("unknown_session");
        }
        String snap = transport.snapshot(sessionId);
        return new JSONObject()
                .put("type", "snapshot")
                .put("sessionId", sessionId)
                .put("snapshot", snap == null ? JSONObject.NULL : snap);
    }

    private JSONObject handleTouch(JSONObject msg, boolean available) throws JSONException {
        long sessionId = msg.optLong("sessionId", 0L);
        if (!available || !activeSessions.contains(sessionId)) {
            return error("unknown_session");
        }
        int action = msg.optInt("action", -1);
        int pointerId = msg.optInt("pointerId", -1);
        int x = msg.optInt("x", -1);
        int y = msg.optInt("y", -1);
        if (action < NativeBridge.TOUCH_DOWN || action > NativeBridge.TOUCH_CANCEL
                || pointerId < 0 || x < 0 || y < 0) {
            return error("invalid_touch");
        }
        boolean accepted = transport.touch(sessionId, action, pointerId, x, y);
        return new JSONObject()
                .put("type", "touch")
                .put("sessionId", sessionId)
                .put("accepted", accepted);
    }

    private JSONObject handleFling(JSONObject msg, boolean available) throws JSONException {
        long sessionId = msg.optLong("sessionId", 0L);
        if (!available || !activeSessions.contains(sessionId)) {
            return error("unknown_session");
        }
        int x = msg.optInt("x", -1);
        int y = msg.optInt("y", -1);
        double vx = msg.optDouble("vx", Double.NaN);
        double vy = msg.optDouble("vy", Double.NaN);
        if (x < 0 || y < 0 || !Double.isFinite(vx) || !Double.isFinite(vy)) {
            return error("invalid_fling");
        }
        boolean accepted = transport.fling(sessionId, x, y, vx, vy);
        return new JSONObject()
                .put("type", "fling")
                .put("sessionId", sessionId)
                .put("accepted", accepted);
    }

    private JSONObject handleText(JSONObject msg, boolean available) throws JSONException {
        long sessionId = msg.optLong("sessionId", 0L);
        if (!available || !activeSessions.contains(sessionId)) {
            return error("unknown_session");
        }
        String text = msg.isNull("text") ? "" : msg.optString("text", "");
        int utf8Bytes = text.getBytes(StandardCharsets.UTF_8).length;
        if (utf8Bytes == 0 || utf8Bytes > MAX_TEXT_BYTES) {
            return error("invalid_text");
        }
        boolean accepted = transport.text(sessionId, text);
        return new JSONObject()
                .put("type", "text")
                .put("sessionId", sessionId)
                .put("accepted", accepted);
    }

    private JSONObject handleKey(JSONObject msg, boolean available) throws JSONException {
        long sessionId = msg.optLong("sessionId", 0L);
        if (!available || !activeSessions.contains(sessionId)) {
            return error("unknown_session");
        }
        int key = msg.optInt("key", -1);
        if (key < NativeBridge.KEY_ENTER || key > NativeBridge.KEY_LEFT) {
            return error("invalid_key");
        }
        boolean accepted = transport.key(sessionId, key);
        return new JSONObject()
                .put("type", "key")
                .put("sessionId", sessionId)
                .put("accepted", accepted);
    }

    private JSONObject handleResize(JSONObject msg, boolean available) throws JSONException {
        long sessionId = msg.optLong("sessionId", 0L);
        if (!available || !activeSessions.contains(sessionId)) {
            return error("unknown_session");
        }
        double widthPx = msg.optDouble("widthPx", Double.NaN);
        double heightPx = msg.optDouble("heightPx", Double.NaN);
        double cellWidthPx = msg.optDouble("cellWidthPx", Double.NaN);
        double cellHeightPx = msg.optDouble("cellHeightPx", Double.NaN);
        if (!Double.isFinite(widthPx) || widthPx <= 0.0
                || !Double.isFinite(heightPx) || heightPx <= 0.0
                || !Double.isFinite(cellWidthPx) || cellWidthPx <= 0.0
                || !Double.isFinite(cellHeightPx) || cellHeightPx <= 0.0) {
            return error("invalid_resize");
        }
        boolean accepted = transport.resize(sessionId, widthPx, heightPx, cellWidthPx, cellHeightPx);
        return new JSONObject()
                .put("type", "resize")
                .put("sessionId", sessionId)
                .put("accepted", accepted);
    }

    private JSONObject handleStop(JSONObject msg, boolean available) throws JSONException {
        long sessionId = msg.optLong("sessionId", 0L);
        if (!activeSessions.remove(sessionId)) {
            return error("unknown_session");
        }
        if (available) {
            try {
                transport.stop(sessionId);
            } catch (RuntimeException ignored) {}
        }
        return new JSONObject()
                .put("type", "stopped")
                .put("sessionId", sessionId);
    }

    private static JSONObject error(String code) {
        try {
            return new JSONObject().put("type", "error").put("code", code);
        } catch (JSONException impossible) {
            return new JSONObject();
        }
    }

    private void post(JSONObject message) {
        WebMessagePort target = port;
        if (target == null || message == null) return;
        try {
            target.postMessage(new WebMessage(message.toString()));
        } catch (RuntimeException ignored) {}
    }
}
