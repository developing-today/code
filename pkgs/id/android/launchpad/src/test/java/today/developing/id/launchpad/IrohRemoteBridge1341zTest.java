package today.developing.id.launchpad;

import org.developingtoday.id.NativeBridge;
import org.json.JSONObject;
import org.junit.Test;

import java.util.ArrayList;
import java.util.List;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/** Pure-JVM JUnit 4 tests for {@link IrohRemoteBridge} message routing and session caps. */
public final class IrohRemoteBridge1341zTest {

    private static final class FakeTransport implements IrohRemoteBridge.Transport {
        boolean available;
        long nextId = 100L;
        final List<Long> stopped = new ArrayList<Long>();

        FakeTransport(boolean available) {
            this.available = available;
        }

        @Override public boolean isAvailable() { return available; }
        @Override public long start(String address, String world, String capability) { return ++nextId; }
        @Override public String snapshot(long sessionId) { return "{\"frame\":1}"; }
        @Override public void stop(long sessionId) { stopped.add(sessionId); }
        @Override public String validateIdUri(String candidate) {
            return candidate.startsWith("id://") ? candidate.trim() : null;
        }
        @Override public boolean touch(long sessionId, int action, int pointerId, int x, int y) { return true; }
        @Override public boolean fling(long sessionId, int x, int y, double vx, double vy) { return true; }
        @Override public boolean text(long sessionId, String text) { return true; }
        @Override public boolean key(long sessionId, int key) { return true; }
        @Override public boolean resize(long sessionId, double w, double h, double cw, double ch) { return true; }
    }

    @Test
    public void fallbackModeReportsRelayAndValidatesIdUrisLocally() throws Exception {
        IrohRemoteBridge bridge = new IrohRemoteBridge(null, new FakeTransport(false));

        JSONObject hello = bridge.helloMessage(Catalog.ORIGIN);
        assertEquals("hello", hello.getString("type"));
        assertEquals(IrohRemoteBridge.PROTOCOL, hello.getString("protocol"));
        assertFalse(hello.getBoolean("nativeAvailable"));
        assertEquals("relay", hello.getString("transport"));

        JSONObject startReply = bridge.handleMessage(
                "{\"type\":\"start\",\"address\":\"node1\",\"capability\":\"cap-1\"}");
        assertEquals("error", startReply.getString("type"));
        assertEquals("native_unavailable", startReply.getString("code"));
        assertEquals("relay", startReply.getString("fallback"));

        JSONObject validUri = bridge.handleMessage("{\"type\":\"validateUri\",\"uri\":\"id://alpha.node/world\"}");
        assertTrue(validUri.getBoolean("valid"));
        assertEquals("fallback", validUri.getString("source"));

        assertNotNull(IrohRemoteBridge.validateFallbackUri("id://peer-1/doc"));
        assertNull(IrohRemoteBridge.validateFallbackUri("https://example.com"));
        assertNull(IrohRemoteBridge.validateFallbackUri("   "));
    }

    @Test
    public void nativeModeEnforcesSessionCapValidatesInputsAndCleansUpOnStopAll() throws Exception {
        FakeTransport transport = new FakeTransport(true);
        IrohRemoteBridge bridge = new IrohRemoteBridge(null, transport);

        List<Long> ids = new ArrayList<Long>();
        for (int i = 0; i < IrohRemoteBridge.MAX_SESSIONS; i++) {
            JSONObject started = bridge.handleMessage(
                    "{\"type\":\"start\",\"address\":\"node-" + i + "\",\"world\":\"w\",\"capability\":\"cap\"}");
            assertEquals("started", started.getString("type"));
            ids.add(started.getLong("sessionId"));
        }
        assertEquals(IrohRemoteBridge.MAX_SESSIONS, bridge.activeSessionCount());

        // 5th session is rejected with session_limit.
        JSONObject capped = bridge.handleMessage(
                "{\"type\":\"start\",\"address\":\"node-extra\",\"capability\":\"cap\"}");
        assertEquals("session_limit", capped.getString("code"));

        long sid = ids.get(0);
        assertEquals("snapshot", bridge.handleMessage("{\"type\":\"snapshot\",\"sessionId\":" + sid + "}")
                .getString("type"));
        assertTrue(bridge.handleMessage(
                "{\"type\":\"touch\",\"sessionId\":" + sid + ",\"action\":" + NativeBridge.TOUCH_DOWN
                        + ",\"pointerId\":0,\"x\":10,\"y\":20}").getBoolean("accepted"));
        assertEquals("invalid_touch", bridge.handleMessage(
                "{\"type\":\"touch\",\"sessionId\":" + sid + ",\"action\":-1,\"pointerId\":0,\"x\":10,\"y\":20}")
                .getString("code"));
        assertTrue(bridge.handleMessage(
                "{\"type\":\"fling\",\"sessionId\":" + sid + ",\"x\":5,\"y\":5,\"vx\":12.5,\"vy\":-3.0}")
                .getBoolean("accepted"));
        assertTrue(bridge.handleMessage(
                "{\"type\":\"text\",\"sessionId\":" + sid + ",\"text\":\"hello\"}").getBoolean("accepted"));
        assertEquals("invalid_text", bridge.handleMessage(
                "{\"type\":\"text\",\"sessionId\":" + sid + ",\"text\":\"\"}").getString("code"));
        assertTrue(bridge.handleMessage(
                "{\"type\":\"key\",\"sessionId\":" + sid + ",\"key\":" + NativeBridge.KEY_ENTER + "}")
                .getBoolean("accepted"));
        assertTrue(bridge.handleMessage(
                "{\"type\":\"resize\",\"sessionId\":" + sid
                        + ",\"widthPx\":800,\"heightPx\":600,\"cellWidthPx\":8,\"cellHeightPx\":16}")
                .getBoolean("accepted"));
        assertEquals("invalid_resize", bridge.handleMessage(
                "{\"type\":\"resize\",\"sessionId\":" + sid
                        + ",\"widthPx\":0,\"heightPx\":600,\"cellWidthPx\":8,\"cellHeightPx\":16}")
                .getString("code"));

        bridge.stopAll();
        assertEquals(0, bridge.activeSessionCount());
        assertEquals(IrohRemoteBridge.MAX_SESSIONS, transport.stopped.size());
    }
}
