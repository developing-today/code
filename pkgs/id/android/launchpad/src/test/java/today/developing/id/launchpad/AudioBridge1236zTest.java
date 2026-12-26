package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

public final class AudioBridge1236zTest {

    @Test
    public void constantsAndPayloadLimitsEnforceExact4096Boundary() {
        assertEquals("id.audio/v1", AudioBridge.PROTOCOL);
        assertEquals(4096, AudioBridge.MAX_MESSAGE_CHARS);
        assertEquals(4096, AudioBridge.MAX_MESSAGE_LENGTH);

        assertFalse(AudioBridge.isAcceptablePayload(null));
        assertFalse(AudioBridge.isAcceptablePayload(""));
        assertFalse(AudioBridge.isWithinMessageLimit(null));
        assertFalse(AudioBridge.isWithinMessageLimit(""));

        String atLimit = "a".repeat(AudioBridge.MAX_MESSAGE_CHARS);
        String overLimit = "a".repeat(AudioBridge.MAX_MESSAGE_CHARS + 1);
        assertTrue(AudioBridge.isAcceptablePayload(atLimit));
        assertTrue(AudioBridge.isWithinMessageLimit(atLimit));
        assertFalse(AudioBridge.isAcceptablePayload(overLimit));
        assertFalse(AudioBridge.isWithinMessageLimit(overLimit));
    }

    @Test
    public void resolveOriginAcceptsOfflineAndHostedAndRejectsExternalOrNull() {
        assertNull(AudioBridge.resolveOrigin(null));
        assertNull(AudioBridge.resolveOrigin(""));
        assertNull(AudioBridge.resolveOrigin("https://evil.example.com/try/"));
        assertEquals(
                "https://appassets.androidplatform.net",
                AudioBridge.resolveOrigin(OfflineAssets.ROOT + "index.html"));
        assertEquals(
                Catalog.ORIGIN,
                AudioBridge.resolveOrigin(Catalog.STORE));
    }

    @Test
    public void messageTypesAndMusicStatesMatchProtocolSpec() {
        assertTrue(AudioBridge.isSupportedMessageType("cue"));
        assertTrue(AudioBridge.isSupportedMessageType("tone"));
        assertTrue(AudioBridge.isSupportedMessageType("music"));
        assertTrue(AudioBridge.isSupportedMessageType("haptic"));
        assertTrue(AudioBridge.isSupportedMessageType("prefs"));
        assertFalse(AudioBridge.isSupportedMessageType("CUE"));
        assertFalse(AudioBridge.isSupportedMessageType("unknown"));
        assertFalse(AudioBridge.isSupportedMessageType(null));

        assertTrue(AudioBridge.isMusicStartState("start"));
        assertTrue(AudioBridge.isMusicStartState("stage"));
        assertFalse(AudioBridge.isMusicStartState("stop"));
        assertFalse(AudioBridge.isMusicStartState(null));

        assertTrue(AudioBridge.isMusicStopState("stop"));
        assertFalse(AudioBridge.isMusicStopState("start"));
        assertFalse(AudioBridge.isMusicStopState(null));
    }

    @Test
    public void numericClampingGuardsNaNInfinityAndOutOfRangeValues() {
        assertEquals(0.5, AudioBridge.finiteOrDefault(Double.NaN, 0.5), 1e-9);
        assertEquals(0.5, AudioBridge.finiteOrDefault(Double.POSITIVE_INFINITY, 0.5), 1e-9);
        assertEquals(0.5, AudioBridge.finiteOrDefault(Double.NEGATIVE_INFINITY, 0.5), 1e-9);
        assertEquals(0.75, AudioBridge.finiteOrDefault(0.75, 0.5), 1e-9);

        assertEquals(0.0, AudioBridge.clampGain(-1.0, 0.5), 1e-9);
        assertEquals(1.0, AudioBridge.clampGain(2.5, 0.5), 1e-9);
        assertEquals(0.5, AudioBridge.clampGain(Double.NaN, 0.5), 1e-9);

        assertEquals(0.1, AudioBridge.clampIntensity(-0.5, 0.55), 1e-9);
        assertEquals(1.0, AudioBridge.clampIntensity(3.0, 0.55), 1e-9);
        assertEquals(0.55, AudioBridge.clampIntensity(Double.POSITIVE_INFINITY, 0.55), 1e-9);
    }

    @Test
    public void unattachedBridgeLifecycleMethodsAreSafeNoOps() {
        AudioBridge bridge = new AudioBridge(null, null);
        assertFalse(bridge.isAttached());
        assertNull(bridge.boundOrigin());

        bridge.attach(null, Catalog.STORE);
        assertFalse(bridge.isAttached());
        assertNull(bridge.boundOrigin());

        bridge.sendPrefs(null);
        bridge.detach();
        bridge.detach();
        assertFalse(bridge.isAttached());
    }
}
