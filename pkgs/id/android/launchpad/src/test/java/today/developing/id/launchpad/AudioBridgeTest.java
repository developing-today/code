package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.*;

public class AudioBridgeTest {
    @Test public void resolveOriginAcceptsOfflineAndHostedPagesOnly() {
        assertEquals("https://appassets.androidplatform.net",
                AudioBridge.resolveOrigin(OfflineAssets.page("chess")));
        assertEquals(Catalog.ORIGIN,
                AudioBridge.resolveOrigin(Catalog.STORE));
        assertNull(AudioBridge.resolveOrigin(null));
        assertNull(AudioBridge.resolveOrigin(""));
        assertNull(AudioBridge.resolveOrigin("https://evil.example/try/player/"));
        assertNull(AudioBridge.resolveOrigin(Catalog.ORIGIN + "/auth/handoff?token=abc"));
    }

    @Test public void finiteOrDefaultReplacesNaNAndInfinities() {
        assertEquals(0.75, AudioBridge.finiteOrDefault(0.75, 1.0), 0.0);
        assertEquals(0.0, AudioBridge.finiteOrDefault(0.0, 1.0), 0.0);
        assertEquals(1.0, AudioBridge.finiteOrDefault(Double.NaN, 1.0), 0.0);
        assertEquals(440.0, AudioBridge.finiteOrDefault(Double.POSITIVE_INFINITY, 440.0), 0.0);
        assertEquals(0.12, AudioBridge.finiteOrDefault(Double.NEGATIVE_INFINITY, 0.12), 0.0);
    }

    @Test public void detachedStateAndNullAttachAreSafeNoOps() {
        AudioBridge bridge = new AudioBridge(null, null);
        assertFalse(bridge.isAttached());
        assertNull(bridge.boundOrigin());
        bridge.attach(null, OfflineAssets.page("chess"));
        assertFalse(bridge.isAttached());
        bridge.sendPrefs(null);
        bridge.detach();
        bridge.detach();
        assertFalse(bridge.isAttached());
        assertNull(bridge.boundOrigin());
    }

    @Test public void isAcceptablePayloadEnforcesNonEmptyAndLengthCap() {
        assertFalse(AudioBridge.isAcceptablePayload(null));
        assertFalse(AudioBridge.isAcceptablePayload(""));
        assertTrue(AudioBridge.isAcceptablePayload("{}"));
        assertTrue(AudioBridge.isAcceptablePayload("a".repeat(AudioBridge.MAX_MESSAGE_CHARS)));
        assertFalse(AudioBridge.isAcceptablePayload("a".repeat(AudioBridge.MAX_MESSAGE_CHARS + 1)));
    }
}
