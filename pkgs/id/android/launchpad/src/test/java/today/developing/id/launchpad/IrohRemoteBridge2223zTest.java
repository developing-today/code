package today.developing.id.launchpad;

import org.developingtoday.id.NativeBridge;
import org.json.JSONObject;
import org.junit.Test;

import java.util.ArrayList;
import java.util.List;

import static org.junit.Assert.*;

public final class IrohRemoteBridge2223zTest {
    private static final class StubTransport implements IrohRemoteBridge.Transport {
        boolean available;
        long nextSessionId = 100L;
        String nextSnapshot = "{\"frame\":1}";
        int validateCalls = 0;
        final List<Long> stopped = new ArrayList<>();

        StubTransport(boolean available) {
            this.available = available;
        }

        @Override public boolean isAvailable() { return available; }
        @Override public long start(String address, String world, String capability) { return nextSessionId; }
        @Override public String snapshot(long sessionId) { return nextSnapshot; }
        @Override public void stop(long sessionId) { stopped.add(sessionId); }
        @Override public String validateIdUri(String candidate) {
            validateCalls++;
            return candidate.startsWith("id://") ? candidate.trim() : null;
        }
        @Override public boolean touch(long sessionId, int action, int pointerId, int x, int y) { return true; }
        @Override public boolean fling(long sessionId, int x, int y, double vx, double vy) { return true; }
        @Override public boolean text(long sessionId, String text) { return true; }
        @Override public boolean key(long sessionId, int key) { return true; }
        @Override public boolean resize(
                long sessionId, double widthPx, double heightPx, double cellWidthPx, double cellHeightPx) {
            return true;
        }
    }

    @Test public void helloMessageReflectsTransportAvailabilityAndOrigin() throws Exception {
        IrohRemoteBridge nativeBridge = new IrohRemoteBridge(null, new StubTransport(true));
        assertFalse(nativeBridge.isAttached());
        assertNull(nativeBridge.boundOrigin());
        assertEquals(0, nativeBridge.activeSessionCount());

        JSONObject helloNative = nativeBridge.helloMessage(Catalog.ORIGIN);
        assertEquals("hello", helloNative.getString("type"));
        assertEquals(IrohRemoteBridge.PROTOCOL, helloNative.getString("protocol"));
        assertTrue(helloNative.getBoolean("nativeAvailable"));
        assertEquals("iroh-jni", helloNative.getString("transport"));
        assertEquals(Catalog.ORIGIN, helloNative.getString("origin"));

        IrohRemoteBridge relayBridge = new IrohRemoteBridge(null, new StubTransport(false));
        JSONObject helloRelay = relayBridge.helloMessage(null);
        assertFalse(helloRelay.getBoolean("nativeAvailable"));
        assertEquals("relay", helloRelay.getString("transport"));
        assertTrue(helloRelay.isNull("origin"));
    }

    @Test public void validateFallbackUriEnforcesSchemeHostAndLengthBounds() throws Exception {
        assertNull(IrohRemoteBridge.validateFallbackUri(null));
        assertNull(IrohRemoteBridge.validateFallbackUri(""));
        assertNull(IrohRemoteBridge.validateFallbackUri("   \t\n "));
        assertNull(IrohRemoteBridge.validateFallbackUri("id://"));
        assertNull(IrohRemoteBridge.validateFallbackUri("id://-bad-host/app"));
        assertNull(IrohRemoteBridge.validateFallbackUri("https://developing-today.workers.dev"));
        assertEquals("id://node.1:443/app/chess?x=1#top",
                IrohRemoteBridge.validateFallbackUri("  id://node.1:443/app/chess?x=1#top  "));

        String maxUri = "id://a/" + "b".repeat(IrohRemoteBridge.MAX_FIELD_CHARS - 7);
        assertEquals(IrohRemoteBridge.MAX_FIELD_CHARS, maxUri.length());
        assertEquals(maxUri, IrohRemoteBridge.validateFallbackUri(maxUri));
        assertNull(IrohRemoteBridge.validateFallbackUri(maxUri + "c"));

        StubTransport transport = new StubTransport(true);
        IrohRemoteBridge bridge = new IrohRemoteBridge(null, transport);
        JSONObject emptyResp = bridge.handleMessage(new JSONObject()
                .put("type", "validateUri").put("uri", "").toString());
        assertFalse(emptyResp.getBoolean("valid"));
        assertTrue(emptyResp.isNull("canonical"));
        assertEquals("iroh-jni", emptyResp.getString("source"));

        JSONObject overResp = bridge.handleMessage(new JSONObject()
                .put("type", "validateUri").put("uri", maxUri + "x").toString());
        assertFalse(overResp.getBoolean("valid"));
        assertEquals(0, transport.validateCalls);
    }

    @Test public void startValidatesFieldBoundsAndNonPositiveSessionIds() throws Exception {
        StubTransport transport = new StubTransport(true);
        IrohRemoteBridge bridge = new IrohRemoteBridge(null, transport);
        String over = "a".repeat(IrohRemoteBridge.MAX_FIELD_CHARS + 1);

        assertEquals("invalid_start", bridge.handleMessage(new JSONObject()
                .put("type", "start").put("address", "   ").put("world", "w").put("capability", "c")
                .toString()).getString("code"));
        assertEquals("invalid_start", bridge.handleMessage(new JSONObject()
                .put("type", "start").put("address", over).put("world", "w").put("capability", "c")
                .toString()).getString("code"));
        assertEquals("invalid_start", bridge.handleMessage(new JSONObject()
                .put("type", "start").put("address", "peer").put("world", over).put("capability", "c")
                .toString()).getString("code"));
        assertEquals("invalid_start", bridge.handleMessage(new JSONObject()
                .put("type", "start").put("address", "peer").put("world", "w").put("capability", "")
                .toString()).getString("code"));
        assertEquals("invalid_start", bridge.handleMessage(new JSONObject()
                .put("type", "start").put("address", "peer").put("world", "w").put("capability", over)
                .toString()).getString("code"));

        transport.nextSessionId = 0L;
        JSONObject zeroStart = bridge.handleMessage(new JSONObject()
                .put("type", "start").put("address", "peer").put("world", "").put("capability", "cap")
                .toString());
        assertEquals("start_failed", zeroStart.getString("code"));
        assertEquals("relay", zeroStart.getString("fallback"));
        assertEquals(0, bridge.activeSessionCount());

        transport.nextSessionId = -5L;
        JSONObject negStart = bridge.handleMessage(new JSONObject()
                .put("type", "start").put("address", "peer").put("world", "").put("capability", "cap")
                .toString());
        assertEquals("start_failed", negStart.getString("code"));
        assertEquals(0, bridge.activeSessionCount());
    }

    @Test public void inputGuardsSnapshotNullUnknownTypeAndDoubleStop() throws Exception {
        StubTransport transport = new StubTransport(true);
        IrohRemoteBridge bridge = new IrohRemoteBridge(null, transport);
        long sid = bridge.handleMessage(new JSONObject()
                .put("type", "start").put("address", "peer").put("world", "app").put("capability", "cap")
                .toString()).getLong("sessionId");

        transport.nextSnapshot = null;
        JSONObject nullSnap = bridge.handleMessage(new JSONObject()
                .put("type", "snapshot").put("sessionId", sid).toString());
        assertEquals("snapshot", nullSnap.getString("type"));
        assertTrue(nullSnap.isNull("snapshot"));

        assertEquals("invalid_touch", bridge.handleMessage(new JSONObject()
                .put("type", "touch").put("sessionId", sid)
                .put("action", NativeBridge.TOUCH_DOWN).put("pointerId", -1).put("x", 0).put("y", 0)
                .toString()).getString("code"));
        assertEquals("invalid_touch", bridge.handleMessage(new JSONObject()
                .put("type", "touch").put("sessionId", sid)
                .put("action", NativeBridge.TOUCH_CANCEL).put("pointerId", 0).put("x", -1).put("y", 0)
                .toString()).getString("code"));
        assertEquals("invalid_fling", bridge.handleMessage(new JSONObject()
                .put("type", "fling").put("sessionId", sid)
                .put("x", -1).put("y", 0).put("vx", 1.0).put("vy", 2.0)
                .toString()).getString("code"));
        assertEquals("invalid_text", bridge.handleMessage(new JSONObject()
                .put("type", "text").put("sessionId", sid).put("text", JSONObject.NULL)
                .toString()).getString("code"));
        assertEquals("invalid_resize", bridge.handleMessage(new JSONObject()
                .put("type", "resize").put("sessionId", sid)
                .put("widthPx", 100.0).put("heightPx", 100.0)
                .put("cellWidthPx", -1.0).put("cellHeightPx", 10.0)
                .toString()).getString("code"));
        assertEquals("unknown_type", bridge.handleMessage(new JSONObject()
                .put("type", "ping").toString()).getString("code"));

        assertEquals("stopped", bridge.handleMessage(new JSONObject()
                .put("type", "stop").put("sessionId", sid).toString()).getString("type"));
        assertEquals("unknown_session", bridge.handleMessage(new JSONObject()
                .put("type", "stop").put("sessionId", sid).toString()).getString("code"));
        assertEquals(List.of(sid), transport.stopped);
    }
}
