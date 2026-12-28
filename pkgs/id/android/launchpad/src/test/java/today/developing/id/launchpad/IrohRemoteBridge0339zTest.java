package today.developing.id.launchpad;

import org.developingtoday.id.NativeBridge;
import org.json.JSONObject;
import org.junit.Test;

import java.util.ArrayList;
import java.util.List;

import static org.junit.Assert.*;

/**
 * Pure JVM regression tests for {@link IrohRemoteBridge} ({@code id.iroh/v1})
 * using a fake {@link IrohRemoteBridge.Transport}.
 */
public final class IrohRemoteBridge0339zTest {
    private static String repeatChar(char c, int count) {
        StringBuilder sb = new StringBuilder(count);
        for (int i = 0; i < count; i++) sb.append(c);
        return sb.toString();
    }

    private static final class FakeTransport implements IrohRemoteBridge.Transport {
        boolean available = true;
        long nextSessionId = 100L;
        final List<Long> stopped = new ArrayList<Long>();

        @Override public boolean isAvailable() { return available; }
        @Override public long start(String address, String world, String capability) { return nextSessionId++; }
        @Override public String snapshot(long sessionId) { return "{\"ok\":true}"; }
        @Override public void stop(long sessionId) { stopped.add(sessionId); }
        @Override public String validateIdUri(String candidate) {
            return candidate != null && candidate.startsWith("id://") ? candidate.trim() : null;
        }
        @Override public boolean touch(long sessionId, int action, int pointerId, int x, int y) { return true; }
        @Override public boolean fling(long sessionId, int x, int y, double vx, double vy) { return true; }
        @Override public boolean text(long sessionId, String text) { return true; }
        @Override public boolean key(long sessionId, int key) { return true; }
        @Override public boolean resize(long sessionId, double w, double h, double cw, double ch) { return true; }
    }

    @Test
    public void fallbackRelayModeAndUriValidation() throws Exception {
        FakeTransport transport = new FakeTransport();
        transport.available = false;
        IrohRemoteBridge bridge = new IrohRemoteBridge(null, transport);

        JSONObject hello = bridge.helloMessage(Catalog.ORIGIN);
        assertEquals("hello", hello.getString("type"));
        assertEquals(IrohRemoteBridge.PROTOCOL, hello.getString("protocol"));
        assertFalse(hello.getBoolean("nativeAvailable"));
        assertEquals("relay", hello.getString("transport"));

        JSONObject startResp = bridge.handleMessage(
                "{\"type\":\"start\",\"address\":\"node-1\",\"world\":\"w1\",\"capability\":\"cap\"}");
        assertEquals("error", startResp.getString("type"));
        assertEquals("native_unavailable", startResp.getString("code"));
        assertEquals("relay", startResp.getString("fallback"));

        assertEquals("id://node.local/world", IrohRemoteBridge.validateFallbackUri("  id://node.local/world  "));
        assertNull(IrohRemoteBridge.validateFallbackUri("https://example.com"));
        assertNull(IrohRemoteBridge.validateFallbackUri("id://bad space"));

        JSONObject validUri = bridge.handleMessage("{\"type\":\"validateUri\",\"uri\":\"id://alpha/demo\"}");
        assertTrue(validUri.getBoolean("valid"));
        assertEquals("fallback", validUri.getString("source"));
    }

    @Test
    public void sessionLimitInputValidationAndStopAllCleanup() throws Exception {
        FakeTransport transport = new FakeTransport();
        IrohRemoteBridge bridge = new IrohRemoteBridge(null, transport);

        // Start MAX_SESSIONS (4) sessions; 5th must fail with session_limit.
        for (int i = 0; i < IrohRemoteBridge.MAX_SESSIONS; i++) {
            JSONObject started = bridge.handleMessage(
                    "{\"type\":\"start\",\"address\":\"peer-" + i + "\",\"world\":\"w\",\"capability\":\"c\"}");
            assertEquals("started", started.getString("type"));
            assertEquals("iroh-jni", started.getString("transport"));
        }
        assertEquals(IrohRemoteBridge.MAX_SESSIONS, bridge.activeSessionCount());

        JSONObject overLimit = bridge.handleMessage(
                "{\"type\":\"start\",\"address\":\"peer-5\",\"world\":\"w\",\"capability\":\"c\"}");
        assertEquals("error", overLimit.getString("type"));
        assertEquals("session_limit", overLimit.getString("code"));

        // Valid and invalid input commands on session 100.
        JSONObject touchOk = bridge.handleMessage(
                "{\"type\":\"touch\",\"sessionId\":100,\"action\":" + NativeBridge.TOUCH_DOWN
                        + ",\"pointerId\":0,\"x\":10,\"y\":20}");
        assertEquals("touch", touchOk.getString("type"));
        assertTrue(touchOk.getBoolean("accepted"));

        JSONObject touchBad = bridge.handleMessage(
                "{\"type\":\"touch\",\"sessionId\":100,\"action\":-1,\"pointerId\":0,\"x\":10,\"y\":20}");
        assertEquals("invalid_touch", touchBad.getString("code"));

        JSONObject textEmpty = bridge.handleMessage("{\"type\":\"text\",\"sessionId\":100,\"text\":\"\"}");
        assertEquals("invalid_text", textEmpty.getString("code"));

        JSONObject textHuge = bridge.handleMessage(
                new JSONObject()
                        .put("type", "text")
                        .put("sessionId", 100L)
                        .put("text", repeatChar('a', IrohRemoteBridge.MAX_TEXT_BYTES + 1))
                        .toString());
        assertEquals("invalid_text", textHuge.getString("code"));

        JSONObject resizeBad = bridge.handleMessage(
                "{\"type\":\"resize\",\"sessionId\":100,\"widthPx\":0,\"heightPx\":100,\"cellWidthPx\":8,\"cellHeightPx\":16}");
        assertEquals("invalid_resize", resizeBad.getString("code"));

        JSONObject snapOk = bridge.handleMessage("{\"type\":\"snapshot\",\"sessionId\":100}");
        assertEquals("snapshot", snapOk.getString("type"));

        // Oversized and malformed messages fail closed.
        assertEquals("invalid_message", bridge.handleMessage("").getString("code"));
        assertEquals("invalid_message",
                bridge.handleMessage(repeatChar(' ', IrohRemoteBridge.MAX_MESSAGE_CHARS + 1)).getString("code"));
        assertEquals("invalid_json", bridge.handleMessage("{bad").getString("code"));
        assertEquals("unknown_type", bridge.handleMessage("{\"type\":\"noop\"}").getString("code"));

        // Stop one session explicitly, then stopAll clears the rest.
        JSONObject stoppedOne = bridge.handleMessage("{\"type\":\"stop\",\"sessionId\":100}");
        assertEquals("stopped", stoppedOne.getString("type"));
        assertEquals(3, bridge.activeSessionCount());

        bridge.stopAll();
        assertEquals(0, bridge.activeSessionCount());
        assertEquals(4, transport.stopped.size());
    }
}
