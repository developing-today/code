package today.developing.id.launchpad;

import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/**
 * Pure JVM tests for {@link AudioPreferences} (#28041): JSON decode/encode,
 * clamping, effective gain, reduced-motion suppression, and immutable updates.
 */
public final class AudioPreferences1932zTest {
    private static final float EPS = 1e-4f;

    @Test
    public void defaultAndDecodeOrDefaultHandleInvalidAndOverlongInputs() {
        assertTrue(AudioPreferences.DEFAULT.isDefault());
        assertTrue(AudioPreferences.DEFAULT.isAudible());
        assertFalse(AudioPreferences.DEFAULT.isSilent());
        assertEquals(0.72f, AudioPreferences.DEFAULT.effectiveSfxGain(), EPS);
        assertEquals(0.42f, AudioPreferences.DEFAULT.effectiveMusicGain(), EPS);

        assertNull(AudioPreferences.decode(null));
        assertNull(AudioPreferences.decode(""));
        assertNull(AudioPreferences.decode("   "));
        assertNull(AudioPreferences.decode("null"));
        assertNull(AudioPreferences.decode("{broken"));

        StringBuilder huge = new StringBuilder("{\"muted\":false,\"pad\":\"");
        for (int i = 0; i < AudioPreferences.LIMIT + 10; i++) huge.append('a');
        huge.append("\"}");
        assertNull(AudioPreferences.decode(huge.toString()));
        assertEquals(AudioPreferences.DEFAULT, AudioPreferences.decodeOrDefault(huge.toString()));
    }

    @Test
    public void decodeSupportsPercentAndFloatVolumesAndInfersMuted() {
        AudioPreferences fromFloat = AudioPreferences.decode(
                "{\"sfx\":true,\"music\":true,\"sfxVolume\":0.5,\"musicVolume\":0.25,\"captions\":true}");
        assertNotNull(fromFloat);
        assertFalse(fromFloat.muted);
        assertEquals(50, fromFloat.sfxPercent);
        assertEquals(25, fromFloat.musicPercent);
        assertTrue(fromFloat.captions);

        // When muted is omitted and both sfx and music are false, muted defaults to true
        AudioPreferences inferredMuted = AudioPreferences.decode("{\"sfx\":false,\"music\":false}");
        assertNotNull(inferredMuted);
        assertTrue(inferredMuted.muted);
        assertTrue(inferredMuted.isSilent());

        // Out-of-range percentages clamp to [0, 100]
        AudioPreferences clamped = AudioPreferences.normalize(false, true, true, -20, 250, true, false, false);
        assertEquals(0, clamped.sfxPercent);
        assertEquals(100, clamped.musicPercent);
        assertEquals(0f, clamped.effectiveSfxGain(), EPS);
        assertEquals(1f, clamped.effectiveMusicGain(), EPS);
    }

    @Test
    public void reducedMotionSuppressesMusicGainAndWebPrefsRespectMutedState() throws Exception {
        AudioPreferences reduced = AudioPreferences.DEFAULT.withReducedMotion(true);
        assertTrue(reduced.isMusicSuppressedByReducedMotion());
        assertEquals(0f, reduced.effectiveMusicGain(), EPS);
        assertEquals(0.72f, reduced.effectiveSfxGain(), EPS);
        assertTrue(reduced.isAudible());

        AudioPreferences muted = reduced.toggleMuted();
        assertTrue(muted.muted);
        assertTrue(muted.isSilent());
        assertFalse(muted.isMusicSuppressedByReducedMotion());

        JSONObject web = muted.toWebPrefsJson();
        assertFalse(web.getBoolean("sfx"));
        assertFalse(web.getBoolean("music"));
        assertTrue(web.getBoolean("reducedMotion"));

        // Encode/decode round-trip preserves key fields
        AudioPreferences roundTrip = AudioPreferences.decode(reduced.encode());
        assertEquals(reduced, roundTrip);
    }

    @Test
    public void adjustAndWithHelpersClampAndUpdateImmutably() {
        AudioPreferences base = AudioPreferences.DEFAULT;
        assertEquals(100, base.adjustSfxPercent(50).sfxPercent);
        assertEquals(0, base.adjustSfxPercent(-200).sfxPercent);
        assertEquals(100, base.adjustMusicPercent(100).musicPercent);
        assertEquals(0, base.adjustMusicPercent(-100).musicPercent);

        AudioPreferences bothZero = base.withVolumes(0, 0);
        assertFalse(bothZero.sfx);
        assertFalse(bothZero.music);
        assertTrue(bothZero.isSilent());

        AudioPreferences reenabled = bothZero.withSfxEnabled(true);
        assertFalse(reenabled.muted);
        assertTrue(reenabled.sfx);
    }
}
