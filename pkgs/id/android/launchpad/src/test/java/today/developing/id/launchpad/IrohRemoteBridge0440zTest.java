package today.developing.id.launchpad;

import org.developingtoday.id.NativeBridge;
import org.json.JSONObject;
import org.junit.Test;

import java.util.ArrayList;
import java.util.List;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/**
 * Hardening unit tests for {@link IrohRemoteBridge} ({@code id.iroh/v1}) covering origin scoping,
 * fallback URI validation, relay fallback metadata, session capacity & duplicate guards, full input
 * validation (touch, fling, UTF-8 text, key, resize), and {@link IrohRemoteBridge#stopAll()} error
 * isolation.
 */
public final class IrohRemoteBridge0440zTest {
    private static final class StubTransport implements IrohRemoteBridge.Transport {
        boolean available = true;
        long nextSessionId = 100L;
        boolean returnFixedSessionId = false;
        long fixedSessionId = 0L;
        String snapshotResult = "{\"ok\":true}";
        boolean acceptInputs = true;
        boolean throwOnSnapshot = false;
        boolean throwOnStop = false;
        final List<Long> stoppedIds = new ArrayList<Long>();

        @Override public boolean isAvailable() { return available; }

        @Override public long start(String address, String world, String capability) {
            return returnFixedSessionId ? fixedSessionId : nextSessionId++;
        }

        @Override public String snapshot(long sessionId) {
            if (throwOnSnapshot) throw new IllegalStateException("jni snapshot boom");
            return snapshotResult;
        }

        @Override public void stop(long sessionId) {
            stoppedIds.add(sessionId);
            if (throwOnStop) throw new IllegalStateException("jni stop boom");
        }

        @Override public String validateIdUri(String candidate) {
            return candidate != null && candidate.startsWith("id://") ? candidate.trim() : null;
        }

        @Override public boolean touch(long sessionId, int action, int pointerId, int x, int y) {
            return acceptInputs;
        }

        @Override public boolean fling(long sessionId, int x, int y, double vx, double vy) {
            return acceptInputs;
        }

        @Override public boolean text(long sessionId, String text) {
            return acceptInputs;
        }

        @Override public boolean key(long sessionId, int key) {
            return acceptInputs;
        }

        @Override public boolean resize(
                long sessionId, double widthPx, double heightPx, double cellWidthPx, double cellHeightPx) {
            return acceptInputs;
        }
    }

    private static String repeatChar(char c, int count) {
        StringBuilder sb = new StringBuilder(count);
        for (int i = 0; i < count; i++) sb.append(c);
        return sb.toString();
    }

    @Test
    public void resolveOriginAndValidateFallbackUriEnforceBoundaries() {
        assertEquals(Catalog.ORIGIN, IrohRemoteBridge.resolveOrigin(Catalog.ORIGIN + "/try/"));
        assertNull(IrohRemoteBridge.resolveOrigin(null));
        assertNull(IrohRemoteBridge.resolveOrigin("https://evil.example/try"));

        assertEquals("id://node-1/world", IrohRemoteBridge.validateFallbackUri("  id://node-1/world  "));
        assertNull(IrohRemoteBridge.validateFallbackUri(null));
        assertNull(IrohRemoteBridge.validateFallbackUri("   "));
        assertNull(IrohRemoteBridge.validateFallbackUri("https://example.com"));
        assertNull(IrohRemoteBridge.validateFallbackUri("id://-bad-start"));
        assertNull(IrohRemoteBridge.validateFallbackUri(
                "id://node/" + repeatChar('a', IrohRemoteBridge.MAX_FIELD_CHARS)));
    }

    @Test
    public void helloAndStatusReflectNativeAndRelayModes() {
        StubTransport transport = new StubTransport();
        transport.available = false;
        IrohRemoteBridge bridge = new IrohRemoteBridge(null, transport);

        JSONObject hello = bridge.helloMessage(null);
        assertEquals("hello", hello.optString("type"));
        assertEquals(IrohRemoteBridge.PROTOCOL, hello.optString("protocol"));
        assertFalse(hello.optBoolean("nativeAvailable"));
        assertEquals("relay", hello.optString("transport"));
        assertTrue(hello.isNull("origin"));

        JSONObject status = bridge.handleMessage("{\"type\":\"status\"}");
        assertEquals("status", status.optString("type"));
        assertEquals("relay", status.optString("transport"));
        assertEquals(0, status.optInt("activeSessions"));
        assertEquals(IrohRemoteBridge.MAX_SESSIONS, status.optInt("maxSessions"));

        JSONObject startRelay = bridge.handleMessage(
                "{\"type\":\"start\",\"address\":\"node1\",\"world\":\"w\",\"capability\":\"cap\"}");
        assertEquals("error", startRelay.optString("type"));
        assertEquals("native_unavailable", startRelay.optString("code"));
        assertEquals("relay", startRelay.optString("fallback"));
    }

    @Test
    public void handleMessageRejectsInvalidFramesAndUnknownTypes() {
        IrohRemoteBridge bridge = new IrohRemoteBridge(null, new StubTransport());
        assertEquals("invalid_message", bridge.handleMessage(null).optString("code"));
        assertEquals("invalid_message", bridge.handleMessage("").optString("code"));
        assertEquals("invalid_message",
                bridge.handleMessage(repeatChar(' ', IrohRemoteBridge.MAX_MESSAGE_CHARS + 1)).optString("code"));
        assertEquals("invalid_json", bridge.handleMessage("{broken").optString("code"));
        assertEquals("unknown_type", bridge.handleMessage("{\"type\":\"noop\"}").optString("code"));
    }

    @Test
    public void startEnforcesFieldValidationSessionLimitDuplicateAndFailureFallback() {
        StubTransport transport = new StubTransport();
        IrohRemoteBridge bridge = new IrohRemoteBridge(null, transport);

        assertEquals("invalid_start", bridge.handleMessage(
                "{\"type\":\"start\",\"address\":\"   \",\"capability\":\"c\"}").optString("code"));
        assertEquals("invalid_start", bridge.handleMessage(
                "{\"type\":\"start\",\"address\":\"n\",\"capability\":\"\"}").optString("code"));
        assertEquals("invalid_start", bridge.handleMessage(
                "{\"type\":\"start\",\"address\":\"n\",\"world\":\""
                        + repeatChar('w', IrohRemoteBridge.MAX_FIELD_CHARS + 1)
                        + "\",\"capability\":\"c\"}").optString("code"));

        transport.returnFixedSessionId = true;
        transport.fixedSessionId = 0L;
        JSONObject zeroStart = bridge.handleMessage(
                "{\"type\":\"start\",\"address\":\"n\",\"capability\":\"c\"}");
        assertEquals("start_failed", zeroStart.optString("code"));
        assertEquals("relay", zeroStart.optString("fallback"));

        transport.fixedSessionId = 77L;
        assertEquals("started", bridge.handleMessage(
                "{\"type\":\"start\",\"address\":\"n\",\"capability\":\"c\"}").optString("type"));
        assertEquals("duplicate_session", bridge.handleMessage(
                "{\"type\":\"start\",\"address\":\"n\",\"capability\":\"c\"}").optString("code"));

        transport.returnFixedSessionId = false;
        for (int i = 1; i < IrohRemoteBridge.MAX_SESSIONS; i++) {
            assertEquals("started", bridge.handleMessage(
                    "{\"type\":\"start\",\"address\":\"n\",\"capability\":\"c\"}").optString("type"));
        }
        assertEquals(IrohRemoteBridge.MAX_SESSIONS, bridge.activeSessionCount());
        assertEquals("session_limit", bridge.handleMessage(
                "{\"type\":\"start\",\"address\":\"n\",\"capability\":\"c\"}").optString("code"));
    }

    @Test
    public void inputHandlersValidateTouchFlingUtf8TextKeyResizeSnapshotAndStop() {
        StubTransport transport = new StubTransport();
        IrohRemoteBridge bridge = new IrohRemoteBridge(null, transport);

        long sid = bridge.handleMessage(
                "{\"type\":\"start\",\"address\":\"n\",\"world\":\"w\",\"capability\":\"c\"}")
                .optLong("sessionId");

        // Touch bounds
        assertTrue(bridge.handleMessage("{\"type\":\"touch\",\"sessionId\":" + sid
                + ",\"action\":" + NativeBridge.TOUCH_DOWN + ",\"pointerId\":0,\"x\":0,\"y\":0}")
                .optBoolean("accepted"));
        assertEquals("invalid_touch", bridge.handleMessage("{\"type\":\"touch\",\"sessionId\":" + sid
                + ",\"action\":" + (NativeBridge.TOUCH_CANCEL + 1) + ",\"pointerId\":0,\"x\":0,\"y\":0}")
                .optString("code"));
        assertEquals("invalid_touch", bridge.handleMessage("{\"type\":\"touch\",\"sessionId\":" + sid
                + ",\"action\":" + NativeBridge.TOUCH_MOVE + ",\"pointerId\":-1,\"x\":0,\"y\":0}")
                .optString("code"));

        // Fling bounds (negative velocities are valid; negative coords or missing velocities are not)
        assertTrue(bridge.handleMessage("{\"type\":\"fling\",\"sessionId\":" + sid
                + ",\"x\":10,\"y\":20,\"vx\":-120.5,\"vy\":45.0}").optBoolean("accepted"));
        assertEquals("invalid_fling", bridge.handleMessage("{\"type\":\"fling\",\"sessionId\":" + sid
                + ",\"x\":-1,\"y\":20,\"vx\":1.0,\"vy\":1.0}").optString("code"));
        assertEquals("invalid_fling", bridge.handleMessage("{\"type\":\"fling\",\"sessionId\":" + sid
                + ",\"x\":1,\"y\":2}").optString("code"));

        // Text UTF-8 byte boundary (1024 4-byte emojis == 4096 bytes OK; 1025 == 4100 bytes rejected)
        StringBuilder okEmojis = new StringBuilder(2048);
        for (int i = 0; i < 1024; i++) okEmojis.append("\uD83D\uDE80");
        assertTrue(bridge.handleMessage("{\"type\":\"text\",\"sessionId\":" + sid
                + ",\"text\":\"" + okEmojis + "\"}").optBoolean("accepted"));
        assertEquals("invalid_text", bridge.handleMessage("{\"type\":\"text\",\"sessionId\":" + sid
                + ",\"text\":\"" + okEmojis + "\uD83D\uDE80\"}").optString("code"));
        assertEquals("invalid_text", bridge.handleMessage("{\"type\":\"text\",\"sessionId\":" + sid
                + ",\"text\":\"\"}").optString("code"));

        // Key bounds
        assertTrue(bridge.handleMessage("{\"type\":\"key\",\"sessionId\":" + sid
                + ",\"key\":" + NativeBridge.KEY_LEFT + "}").optBoolean("accepted"));
        assertEquals("invalid_key", bridge.handleMessage("{\"type\":\"key\",\"sessionId\":" + sid
                + ",\"key\":" + (NativeBridge.KEY_LEFT + 1) + "}").optString("code"));

        // Resize bounds
        assertTrue(bridge.handleMessage("{\"type\":\"resize\",\"sessionId\":" + sid
                + ",\"widthPx\":800,\"heightPx\":600,\"cellWidthPx\":8,\"cellHeightPx\":16}")
                .optBoolean("accepted"));
        assertEquals("invalid_resize", bridge.handleMessage("{\"type\":\"resize\",\"sessionId\":" + sid
                + ",\"widthPx\":0,\"heightPx\":600,\"cellWidthPx\":8,\"cellHeightPx\":16}")
                .optString("code"));

        // Snapshot + transport failure isolation
        transport.snapshotResult = null;
        JSONObject nullSnap = bridge.handleMessage("{\"type\":\"snapshot\",\"sessionId\":" + sid + "}");
        assertEquals("snapshot", nullSnap.optString("type"));
        assertTrue(nullSnap.isNull("snapshot"));

        transport.throwOnSnapshot = true;
        assertEquals("transport_failed", bridge.handleMessage(
                "{\"type\":\"snapshot\",\"sessionId\":" + sid + "}").optString("code"));

        // Stop swallows transport exception and prevents duplicate stop
        transport.throwOnStop = true;
        JSONObject stopped = bridge.handleMessage("{\"type\":\"stop\",\"sessionId\":" + sid + "}");
        assertEquals("stopped", stopped.optString("type"));
        assertEquals(0, bridge.activeSessionCount());
        assertEquals("unknown_session", bridge.handleMessage(
                "{\"type\":\"stop\",\"sessionId\":" + sid + "}").optString("code"));
    }

    @Test
    public void stopAllContinuesAcrossTransportExceptions() {
        StubTransport transport = new StubTransport();
        IrohRemoteBridge bridge = new IrohRemoteBridge(null, transport);
        long s1 = bridge.handleMessage(
                "{\"type\":\"start\",\"address\":\"a\",\"capability\":\"c\"}").optLong("sessionId");
        long s2 = bridge.handleMessage(
                "{\"type\":\"start\",\"address\":\"b\",\"capability\":\"c\"}").optLong("sessionId");

        transport.throwOnStop = true;
        bridge.stopAll();
        assertEquals(0, bridge.activeSessionCount());
        assertEquals(2, transport.stoppedIds.size());
        assertTrue(transport.stoppedIds.contains(s1));
        assertTrue(transport.stoppedIds.contains(s2));
    }
}
