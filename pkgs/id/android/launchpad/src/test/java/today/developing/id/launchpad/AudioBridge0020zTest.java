package today.developing.id.launchpad;

import org.junit.Test;
import static org.junit.Assert.*;

/**
 * Pure-JVM boundary and contract tests for AudioBridge origin scoping,
 * payload length limits, message-type allowlists, gain/intensity clamping,
 * and null-safe detached lifecycle guards.
 */
public class AudioBridge0020zTest {
    @Test
    public void protocolConstantsAndOriginResolutionRespectOfflineAndHostedBoundaries() {
        assertEquals("id.audio/v1", AudioBridge.PROTOCOL);
        assertEquals(4096, AudioBridge.MAX_MESSAGE_CHARS);
        assertEquals(4096, AudioBridge.MAX_MESSAGE_LENGTH);

        assertNull(AudioBridge.resolveOrigin(null));
        assertNull(AudioBridge.resolveOrigin(""));
        assertNull(AudioBridge.resolveOrigin("https://evil.example/page"));
        assertNull(AudioBridge.resolveOrigin("javascript:alert(1)"));
        assertEquals(
                "https://appassets.androidplatform.net",
                AudioBridge.resolveOrigin(OfflineAssets.ROOT + "index.html"));
        assertNull(AudioBridge.resolveOrigin(Catalog.ORIGIN + "/"));
        assertEquals(
                Catalog.ORIGIN,
                AudioBridge.resolveOrigin(Catalog.ORIGIN + "/try/player/"));
    }

    @Test
    public void payloadLimitHelpersEnforceExact4096Boundary() {
        assertFalse(AudioBridge.isAcceptablePayload(null));
        assertFalse(AudioBridge.isAcceptablePayload(""));
        assertFalse(AudioBridge.isWithinMessageLimit(null));
        assertFalse(AudioBridge.isWithinMessageLimit(""));

        String atLimit = "a".repeat(AudioBridge.MAX_MESSAGE_CHARS);
        String overLimit = atLimit + "b";
        assertTrue(AudioBridge.isAcceptablePayload(atLimit));
        assertTrue(AudioBridge.isWithinMessageLimit(atLimit));
        assertFalse(AudioBridge.isAcceptablePayload(overLimit));
        assertFalse(AudioBridge.isWithinMessageLimit(overLimit));
    }

    @Test
    public void messageTypeAndMusicStateAllowlistsRejectUnknownValues() {
        for (String valid : new String[]{"cue", "tone", "music", "haptic", "prefs"}) {
            assertTrue(AudioBridge.isSupportedMessageType(valid));
        }
        for (String invalid : new String[]{null, "", "CUE", "hello", "setPrefs", "eval"}) {
            assertFalse(AudioBridge.isSupportedMessageType(invalid));
        }

        assertTrue(AudioBridge.isMusicStartState("start"));
        assertTrue(AudioBridge.isMusicStartState("stage"));
        assertFalse(AudioBridge.isMusicStartState("stop"));
        assertFalse(AudioBridge.isMusicStartState(null));

        assertTrue(AudioBridge.isMusicStopState("stop"));
        assertFalse(AudioBridge.isMusicStopState("start"));
        assertFalse(AudioBridge.isMusicStopState(null));
    }

    @Test
    public void finiteOrDefaultAndClampingHelpersHandleNonFiniteAndBounds() {
        assertEquals(0.75, AudioBridge.finiteOrDefault(0.75, 1.0), 1e-9);
        assertEquals(1.0, AudioBridge.finiteOrDefault(Double.NaN, 1.0), 1e-9);
        assertEquals(0.5, AudioBridge.finiteOrDefault(Double.POSITIVE_INFINITY, 0.5), 1e-9);
        assertEquals(0.5, AudioBridge.finiteOrDefault(Double.NEGATIVE_INFINITY, 0.5), 1e-9);

        assertEquals(0.0, AudioBridge.clampGain(-0.2, 0.5), 1e-9);
        assertEquals(1.0, AudioBridge.clampGain(2.5, 0.5), 1e-9);
        assertEquals(0.4, AudioBridge.clampGain(Double.NaN, 0.4), 1e-9);
        assertEquals(1.0, AudioBridge.clampGain(Double.NaN, 2.0), 1e-9);

        assertEquals(0.1, AudioBridge.clampIntensity(0.0, 0.55), 1e-9);
        assertEquals(0.1, AudioBridge.clampIntensity(-1.0, 0.55), 1e-9);
        assertEquals(1.0, AudioBridge.clampIntensity(1.5, 0.55), 1e-9);
        assertEquals(0.55, AudioBridge.clampIntensity(Double.NaN, 0.55), 1e-9);
    }

    @Test
    public void detachedBridgeGuardsNullArgumentsSafely() {
        AudioBridge bridge = new AudioBridge(null, null);
        assertFalse(bridge.isAttached());
        assertNull(bridge.boundOrigin());
        bridge.attach(null, OfflineAssets.ROOT + "index.html");
        assertFalse(bridge.isAttached());
        bridge.sendPrefs(null);
        bridge.detach();
        assertFalse(bridge.isAttached());
        assertNull(bridge.boundOrigin());
    }
}
