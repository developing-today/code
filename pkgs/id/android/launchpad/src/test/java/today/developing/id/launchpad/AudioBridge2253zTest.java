package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.*;

public class AudioBridge2253zTest {
    @Test public void protocolAndLimitConstantsMatch() {
        assertEquals("id.audio/v1", AudioBridge.PROTOCOL);
        assertEquals(4096, AudioBridge.MAX_MESSAGE_CHARS);
        assertEquals(AudioBridge.MAX_MESSAGE_CHARS, AudioBridge.MAX_MESSAGE_LENGTH);
    }

    @Test public void isWithinMessageLimitEnforcesBounds() {
        assertFalse(AudioBridge.isWithinMessageLimit(null));
        assertFalse(AudioBridge.isWithinMessageLimit(""));
        assertTrue(AudioBridge.isWithinMessageLimit("a"));
        assertTrue(AudioBridge.isWithinMessageLimit("x".repeat(AudioBridge.MAX_MESSAGE_LENGTH)));
        assertFalse(AudioBridge.isWithinMessageLimit("x".repeat(AudioBridge.MAX_MESSAGE_LENGTH + 1)));
    }

    @Test public void isSupportedMessageTypeMatchesExactAllowlist() {
        for (String allowed : new String[]{"cue", "tone", "music", "haptic", "prefs"}) {
            assertTrue("expected supported: " + allowed, AudioBridge.isSupportedMessageType(allowed));
        }
        for (String rejected : new String[]{null, "", "CUE", "hello", "setPrefs", "unknown"}) {
            assertFalse("expected unsupported: " + rejected, AudioBridge.isSupportedMessageType(rejected));
        }
    }

    @Test public void musicStartAndStopStateHelpersAreDisjoint() {
        assertTrue(AudioBridge.isMusicStartState("start"));
        assertTrue(AudioBridge.isMusicStartState("stage"));
        assertFalse(AudioBridge.isMusicStartState("stop"));
        assertFalse(AudioBridge.isMusicStartState(""));
        assertFalse(AudioBridge.isMusicStartState(null));

        assertTrue(AudioBridge.isMusicStopState("stop"));
        assertFalse(AudioBridge.isMusicStopState("start"));
        assertFalse(AudioBridge.isMusicStopState("stage"));
        assertFalse(AudioBridge.isMusicStopState(null));
    }

    @Test public void clampGainAndClampIntensityBoundFiniteAndNonFiniteInputs() {
        assertEquals(0.0, AudioBridge.clampGain(-0.5, 0.5), 0.0);
        assertEquals(0.4, AudioBridge.clampGain(0.4, 0.5), 0.0);
        assertEquals(1.0, AudioBridge.clampGain(2.5, 0.5), 0.0);
        assertEquals(0.5, AudioBridge.clampGain(Double.NaN, 0.5), 0.0);
        assertEquals(1.0, AudioBridge.clampGain(Double.POSITIVE_INFINITY, 1.5), 0.0);
        assertEquals(0.0, AudioBridge.clampGain(Double.NEGATIVE_INFINITY, -0.2), 0.0);

        assertEquals(0.1, AudioBridge.clampIntensity(0.0, 0.55), 0.0);
        assertEquals(0.1, AudioBridge.clampIntensity(-1.0, 0.55), 0.0);
        assertEquals(0.65, AudioBridge.clampIntensity(0.65, 0.55), 0.0);
        assertEquals(1.0, AudioBridge.clampIntensity(1.8, 0.55), 0.0);
        assertEquals(0.55, AudioBridge.clampIntensity(Double.NaN, 0.55), 0.0);
        assertEquals(0.1, AudioBridge.clampIntensity(Double.NaN, 0.01), 0.0);
    }
}
