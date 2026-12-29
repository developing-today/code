package today.developing.id.launchpad;

import org.developingtoday.id.NativeBridge;
import org.json.JSONObject;
import org.junit.Test;

import java.util.ArrayList;
import java.util.List;

import static org.junit.Assert.*;

public class IrohRemoteBridgeTest {
    private static final class FakeTransport implements IrohRemoteBridge.Transport {
        final boolean available;
        long nextId = 10L;
        final List<Long> stopped = new ArrayList<>();
        int lastAction = -1;
        double lastVx = Double.NaN;
        double lastVy = Double.NaN;
        String lastText;
        int lastKey = -1;
        double lastWidthPx = Double.NaN;
        double lastHeightPx = Double.NaN;
        double lastCellWidthPx = Double.NaN;
        double lastCellHeightPx = Double.NaN;

        FakeTransport(boolean available) {
            this.available = available;
        }

        @Override public boolean isAvailable() { return available; }

        @Override public long start(String address, String world, String capability) {
            return nextId++;
        }

        @Override public String snapshot(long sessionId) {
            return "{\"status\":\"connected\",\"session\":" + sessionId + "}";
        }

        @Override public void stop(long sessionId) {
            stopped.add(sessionId);
        }

        @Override public String validateIdUri(String candidate) {
            return candidate.startsWith("id://") ? candidate.trim() : null;
        }

        @Override public boolean touch(long sessionId, int action, int pointerId, int x, int y) {
            lastAction = action;
            return true;
        }

        @Override public boolean fling(long sessionId, int x, int y, double vx, double vy) {
            lastVx = vx;
            lastVy = vy;
            return true;
        }

        @Override public boolean text(long sessionId, String text) {
            lastText = text;
            return true;
        }

        @Override public boolean key(long sessionId, int key) {
            lastKey = key;
            return true;
        }

        @Override public boolean resize(
                long sessionId,
                double widthPx,
                double heightPx,
                double cellWidthPx,
                double cellHeightPx) {
            lastWidthPx = widthPx;
            lastHeightPx = heightPx;
            lastCellWidthPx = cellWidthPx;
            lastCellHeightPx = cellHeightPx;
            return true;
        }
    }

    @Test public void resolveOriginAllowsHostedPagesOnly() {
        assertEquals(Catalog.ORIGIN, IrohRemoteBridge.resolveOrigin(Catalog.STORE));
        assertNull(IrohRemoteBridge.resolveOrigin(null));
        assertNull(IrohRemoteBridge.resolveOrigin(""));
        assertNull(IrohRemoteBridge.resolveOrigin("http://developing-today.workers.dev/try/store/"));
        assertNull(IrohRemoteBridge.resolveOrigin("https://evil.example/try/player/"));
        assertNull(IrohRemoteBridge.resolveOrigin(Catalog.ORIGIN + "/auth/handoff?token=abc"));
        assertNull(IrohRemoteBridge.resolveOrigin(OfflineAssets.page("chess")));
    }

    @Test public void unavailableNativeReportsRelayFallback() throws Exception {
        IrohRemoteBridge bridge = new IrohRemoteBridge(null, new FakeTransport(false));
        JSONObject status = bridge.handleMessage(new JSONObject().put("type", "status").toString());
        assertEquals("status", status.getString("type"));
        assertFalse(status.getBoolean("nativeAvailable"));
        assertEquals("relay", status.getString("transport"));
        assertEquals(IrohRemoteBridge.MAX_SESSIONS, status.getInt("maxSessions"));

        JSONObject start = bridge.handleMessage(new JSONObject()
                .put("type", "start")
                .put("address", "node-abc")
                .put("world", "chess")
                .put("capability", "cap-token")
                .toString());
        assertEquals("error", start.getString("type"));
        assertEquals("native_unavailable", start.getString("code"));
        assertEquals("relay", start.getString("fallback"));

        JSONObject goodUri = bridge.handleMessage(new JSONObject()
                .put("type", "validateUri")
                .put("uri", "id://demo/app/chess")
                .toString());
        assertTrue(goodUri.getBoolean("valid"));
        assertEquals("id://demo/app/chess", goodUri.getString("canonical"));
        assertEquals("fallback", goodUri.getString("source"));

        JSONObject badUri = bridge.handleMessage(new JSONObject()
                .put("type", "validateUri")
                .put("uri", "javascript:alert(1)")
                .toString());
        assertFalse(badUri.getBoolean("valid"));
        assertTrue(badUri.isNull("canonical"));
    }

    @Test public void fullNativeLifecycleValidatesInputsAndCleansUpSessions() throws Exception {
        FakeTransport transport = new FakeTransport(true);
        IrohRemoteBridge bridge = new IrohRemoteBridge(null, transport);

        JSONObject started = bridge.handleMessage(new JSONObject()
                .put("type", "start")
                .put("address", "peer-addr-1")
                .put("world", "driftline")
                .put("capability", "secret-cap")
                .toString());
        assertEquals("started", started.getString("type"));
        long sid = started.getLong("sessionId");
        assertEquals("iroh-jni", started.getString("transport"));
        assertEquals(1, bridge.activeSessionCount());

        JSONObject snap = bridge.handleMessage(new JSONObject()
                .put("type", "snapshot")
                .put("sessionId", sid)
                .toString());
        assertEquals("snapshot", snap.getString("type"));
        assertTrue(snap.getString("snapshot").contains("connected"));

        JSONObject badTouch = bridge.handleMessage(new JSONObject()
                .put("type", "touch")
                .put("sessionId", sid)
                .put("action", 99)
                .put("pointerId", 0)
                .put("x", 1)
                .put("y", 2)
                .toString());
        assertEquals("error", badTouch.getString("type"));
        assertEquals("invalid_touch", badTouch.getString("code"));

        JSONObject goodTouch = bridge.handleMessage(new JSONObject()
                .put("type", "touch")
                .put("sessionId", sid)
                .put("action", NativeBridge.TOUCH_DOWN)
                .put("pointerId", 0)
                .put("x", 4)
                .put("y", 5)
                .toString());
        assertTrue(goodTouch.getBoolean("accepted"));
        assertEquals(NativeBridge.TOUCH_DOWN, transport.lastAction);

        JSONObject badFling = bridge.handleMessage(new JSONObject()
                .put("type", "fling")
                .put("sessionId", sid)
                .put("x", 4)
                .put("y", 5)
                .put("vx", "not-a-number")
                .put("vy", 1.0)
                .toString());
        assertEquals("error", badFling.getString("type"));
        assertEquals("invalid_fling", badFling.getString("code"));

        JSONObject goodFling = bridge.handleMessage(new JSONObject()
                .put("type", "fling")
                .put("sessionId", sid)
                .put("x", 4)
                .put("y", 5)
                .put("vx", 12.5)
                .put("vy", -6.0)
                .toString());
        assertTrue(goodFling.getBoolean("accepted"));
        assertEquals(12.5, transport.lastVx, 0.0);
        assertEquals(-6.0, transport.lastVy, 0.0);

        JSONObject unknown = bridge.handleMessage(new JSONObject()
                .put("type", "snapshot")
                .put("sessionId", 9999L)
                .toString());
        assertEquals("error", unknown.getString("type"));
        assertEquals("unknown_session", unknown.getString("code"));

        JSONObject stopped = bridge.handleMessage(new JSONObject()
                .put("type", "stop")
                .put("sessionId", sid)
                .toString());
        assertEquals("stopped", stopped.getString("type"));
        assertEquals(0, bridge.activeSessionCount());
        assertEquals(List.of(sid), transport.stopped);

        JSONObject leak1 = bridge.handleMessage(new JSONObject()
                .put("type", "start")
                .put("address", "peer-2")
                .put("world", "chess")
                .put("capability", "cap-2")
                .toString());
        long sid2 = leak1.getLong("sessionId");
        bridge.detach();
        assertEquals(0, bridge.activeSessionCount());
        assertTrue(transport.stopped.contains(sid2));
    }

    @Test public void enforcesMaxSessionCapAndRejectsOversizedOrMalformedMessages() throws Exception {
        IrohRemoteBridge bridge = new IrohRemoteBridge(null, new FakeTransport(true));
        for (int i = 0; i < IrohRemoteBridge.MAX_SESSIONS; i++) {
            JSONObject res = bridge.handleMessage(new JSONObject()
                    .put("type", "start")
                    .put("address", "peer-" + i)
                    .put("world", "chess")
                    .put("capability", "cap-" + i)
                    .toString());
            assertEquals("started", res.getString("type"));
        }
        JSONObject capped = bridge.handleMessage(new JSONObject()
                .put("type", "start")
                .put("address", "peer-overflow")
                .put("world", "chess")
                .put("capability", "cap-overflow")
                .toString());
        assertEquals("error", capped.getString("type"));
        assertEquals("session_limit", capped.getString("code"));

        assertEquals("invalid_message", bridge.handleMessage(null).getString("code"));
        assertEquals("invalid_message", bridge.handleMessage("").getString("code"));
        assertEquals("invalid_message", bridge.handleMessage("x".repeat(IrohRemoteBridge.MAX_MESSAGE_CHARS + 1)).getString("code"));
        assertEquals("invalid_json", bridge.handleMessage("{bad").getString("code"));
        bridge.stopAll();
        assertEquals(0, bridge.activeSessionCount());
    }

    @Test public void isolatesTransportRuntimeExceptionsAndRejectsDuplicateSessionIds() throws Exception {
        IrohRemoteBridge.Transport flaky = new IrohRemoteBridge.Transport() {
            boolean throwOnStart = true;
            @Override public boolean isAvailable() { return true; }
            @Override public long start(String address, String world, String capability) {
                if (throwOnStart) throw new IllegalStateException("jni boom");
                return 42L;
            }
            @Override public String snapshot(long sessionId) { throw new IllegalStateException("snap boom"); }
            @Override public void stop(long sessionId) { throw new IllegalStateException("stop boom"); }
            @Override public String validateIdUri(String candidate) { throw new IllegalStateException("uri boom"); }
            @Override public boolean touch(long sessionId, int action, int pointerId, int x, int y) {
                throw new IllegalStateException("touch boom");
            }
            @Override public boolean fling(long sessionId, int x, int y, double vx, double vy) {
                throw new IllegalStateException("fling boom");
            }
            @Override public boolean text(long sessionId, String text) {
                throw new IllegalStateException("text boom");
            }
            @Override public boolean key(long sessionId, int key) {
                throw new IllegalStateException("key boom");
            }
            @Override public boolean resize(
                    long sessionId,
                    double widthPx,
                    double heightPx,
                    double cellWidthPx,
                    double cellHeightPx) {
                throw new IllegalStateException("resize boom");
            }
        };
        IrohRemoteBridge bridge = new IrohRemoteBridge(null, flaky);

        JSONObject failedStart = bridge.handleMessage(new JSONObject()
                .put("type", "start")
                .put("address", "peer-1")
                .put("world", "chess")
                .put("capability", "cap-1")
                .toString());
        assertEquals("error", failedStart.getString("type"));
        assertEquals("transport_failed", failedStart.getString("code"));
        assertEquals(0, bridge.activeSessionCount());

        JSONObject failedUri = bridge.handleMessage(new JSONObject()
                .put("type", "validateUri")
                .put("uri", "id://demo/app/chess")
                .toString());
        assertEquals("transport_failed", failedUri.getString("code"));

        // Allow start to return a fixed session ID and verify duplicate rejection + fault-tolerant stop.
        IrohRemoteBridge dupBridge = new IrohRemoteBridge(null, new IrohRemoteBridge.Transport() {
            @Override public boolean isAvailable() { return true; }
            @Override public long start(String address, String world, String capability) { return 77L; }
            @Override public String snapshot(long sessionId) { throw new IllegalStateException("snap boom"); }
            @Override public void stop(long sessionId) { throw new IllegalStateException("stop boom"); }
            @Override public String validateIdUri(String candidate) { return candidate; }
            @Override public boolean touch(long sessionId, int action, int pointerId, int x, int y) {
                throw new IllegalStateException("touch boom");
            }
            @Override public boolean fling(long sessionId, int x, int y, double vx, double vy) {
                throw new IllegalStateException("fling boom");
            }
            @Override public boolean text(long sessionId, String text) {
                throw new IllegalStateException("text boom");
            }
            @Override public boolean key(long sessionId, int key) {
                throw new IllegalStateException("key boom");
            }
            @Override public boolean resize(
                    long sessionId,
                    double widthPx,
                    double heightPx,
                    double cellWidthPx,
                    double cellHeightPx) {
                throw new IllegalStateException("resize boom");
            }
        });
        JSONObject first = dupBridge.handleMessage(new JSONObject()
                .put("type", "start")
                .put("address", "peer-a")
                .put("world", "chess")
                .put("capability", "cap-a")
                .toString());
        assertEquals("started", first.getString("type"));
        JSONObject second = dupBridge.handleMessage(new JSONObject()
                .put("type", "start")
                .put("address", "peer-b")
                .put("world", "chess")
                .put("capability", "cap-b")
                .toString());
        assertEquals("duplicate_session", second.getString("code"));
        assertEquals(1, dupBridge.activeSessionCount());

        assertEquals("transport_failed", dupBridge.handleMessage(new JSONObject()
                .put("type", "snapshot").put("sessionId", 77L).toString()).getString("code"));
        assertEquals("transport_failed", dupBridge.handleMessage(new JSONObject()
                .put("type", "touch").put("sessionId", 77L).put("action", NativeBridge.TOUCH_DOWN)
                .put("pointerId", 0).put("x", 1).put("y", 2).toString()).getString("code"));
        assertEquals("transport_failed", dupBridge.handleMessage(new JSONObject()
                .put("type", "fling").put("sessionId", 77L).put("x", 1).put("y", 2)
                .put("vx", 1.0).put("vy", 2.0).toString()).getString("code"));

        assertEquals("transport_failed", dupBridge.handleMessage(new JSONObject()
                .put("type", "text").put("sessionId", 77L).put("text", "hi").toString()).getString("code"));
        assertEquals("transport_failed", dupBridge.handleMessage(new JSONObject()
                .put("type", "key").put("sessionId", 77L).put("key", NativeBridge.KEY_ENTER).toString()).getString("code"));
        assertEquals("transport_failed", dupBridge.handleMessage(new JSONObject()
                .put("type", "resize").put("sessionId", 77L)
                .put("widthPx", 1080.0).put("heightPx", 1500.0)
                .put("cellWidthPx", 22.5).put("cellHeightPx", 50.0).toString()).getString("code"));

        JSONObject stopped = dupBridge.handleMessage(new JSONObject()
                .put("type", "stop").put("sessionId", 77L).toString());
        assertEquals("stopped", stopped.getString("type"));
        assertEquals(0, dupBridge.activeSessionCount());
    }

    @Test public void textKeyAndResizeValidateBoundsAndForwardToTransport() throws Exception {
        FakeTransport transport = new FakeTransport(true);
        IrohRemoteBridge bridge = new IrohRemoteBridge(null, transport);

        long sid = bridge.handleMessage(new JSONObject()
                .put("type", "start")
                .put("address", "peer-text")
                .put("world", "terminal")
                .put("capability", "cap-text")
                .toString()).getLong("sessionId");

        // Text: empty and >4096 UTF-8 bytes rejected; exact 4096 UTF-8 bytes accepted.
        assertEquals("invalid_text", bridge.handleMessage(new JSONObject()
                .put("type", "text").put("sessionId", sid).put("text", "").toString()).getString("code"));
        String exactUtf8 = "é".repeat(IrohRemoteBridge.MAX_TEXT_BYTES / 2);
        JSONObject okText = bridge.handleMessage(new JSONObject()
                .put("type", "text").put("sessionId", sid).put("text", exactUtf8).toString());
        assertEquals("text", okText.getString("type"));
        assertTrue(okText.getBoolean("accepted"));
        assertEquals(exactUtf8, transport.lastText);
        assertEquals("invalid_text", bridge.handleMessage(new JSONObject()
                .put("type", "text").put("sessionId", sid).put("text", exactUtf8 + "x").toString()).getString("code"));

        // Keys: 0..=7 accepted; -1 and 8 rejected.
        assertEquals("invalid_key", bridge.handleMessage(new JSONObject()
                .put("type", "key").put("sessionId", sid).put("key", -1).toString()).getString("code"));
        assertEquals("invalid_key", bridge.handleMessage(new JSONObject()
                .put("type", "key").put("sessionId", sid).put("key", NativeBridge.KEY_LEFT + 1).toString()).getString("code"));
        JSONObject okKey = bridge.handleMessage(new JSONObject()
                .put("type", "key").put("sessionId", sid).put("key", NativeBridge.KEY_LEFT).toString());
        assertEquals("key", okKey.getString("type"));
        assertTrue(okKey.getBoolean("accepted"));
        assertEquals(NativeBridge.KEY_LEFT, transport.lastKey);

        // Resize: non-positive or non-finite rejected; positive finite accepted.
        assertEquals("invalid_resize", bridge.handleMessage(new JSONObject()
                .put("type", "resize").put("sessionId", sid)
                .put("widthPx", 0.0).put("heightPx", 1500.0)
                .put("cellWidthPx", 22.5).put("cellHeightPx", 50.0).toString()).getString("code"));
        assertEquals("invalid_resize", bridge.handleMessage(new JSONObject()
                .put("type", "resize").put("sessionId", sid)
                .put("widthPx", 1080.0).put("heightPx", "nan")
                .put("cellWidthPx", 22.5).put("cellHeightPx", 50.0).toString()).getString("code"));
        JSONObject okResize = bridge.handleMessage(new JSONObject()
                .put("type", "resize").put("sessionId", sid)
                .put("widthPx", 1080.0).put("heightPx", 1500.0)
                .put("cellWidthPx", 22.5).put("cellHeightPx", 50.0).toString());
        assertEquals("resize", okResize.getString("type"));
        assertTrue(okResize.getBoolean("accepted"));
        assertEquals(1080.0, transport.lastWidthPx, 0.0);
        assertEquals(1500.0, transport.lastHeightPx, 0.0);
        assertEquals(22.5, transport.lastCellWidthPx, 0.0);
        assertEquals(50.0, transport.lastCellHeightPx, 0.0);

        // Unknown sessions are rejected across all three message types.
        assertEquals("unknown_session", bridge.handleMessage(new JSONObject()
                .put("type", "text").put("sessionId", 9999L).put("text", "hi").toString()).getString("code"));
        assertEquals("unknown_session", bridge.handleMessage(new JSONObject()
                .put("type", "key").put("sessionId", 9999L).put("key", NativeBridge.KEY_ENTER).toString()).getString("code"));
        assertEquals("unknown_session", bridge.handleMessage(new JSONObject()
                .put("type", "resize").put("sessionId", 9999L)
                .put("widthPx", 100.0).put("heightPx", 100.0)
                .put("cellWidthPx", 10.0).put("cellHeightPx", 10.0).toString()).getString("code"));

        bridge.stopAll();
    }
}
