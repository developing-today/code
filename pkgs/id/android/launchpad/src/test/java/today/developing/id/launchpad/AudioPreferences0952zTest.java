package today.developing.id.launchpad;

import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.*;

/** Edge-case tests for AudioPreferences volume clamping, channel toggles, and JSON parsing. */
public final class AudioPreferences0952zTest {

    @Test
    public void decodeOrDefaultReturnsDefaultOnMalformedOrOversizedInput() {
        assertEquals(AudioPreferences.DEFAULT, AudioPreferences.decodeOrDefault(null));
        assertEquals(AudioPreferences.DEFAULT, AudioPreferences.decodeOrDefault("   "));
        assertEquals(AudioPreferences.DEFAULT, AudioPreferences.decodeOrDefault("null"));
        assertEquals(AudioPreferences.DEFAULT, AudioPreferences.decodeOrDefault("{not-json"));
        assertTrue(AudioPreferences.decodeOrDefault("").isDefault());
        assertFalse(AudioPreferences.DEFAULT.withCaptions(true).isDefault());
    }

    @Test
    public void percentFieldsTakePrecedenceOverFloatVolumeFields() {
        AudioPreferences parsed = AudioPreferences.decode(
                "{\"sfxPercent\":35,\"sfxVolume\":0.99,\"musicPercent\":80,\"musicVolume\":0.10}");
        assertNotNull(parsed);
        assertEquals(35, parsed.sfxPercent);
        assertEquals(80, parsed.musicPercent);

        AudioPreferences fallbackFloat = AudioPreferences.decode(
                "{\"sfxPercent\":\"bad\",\"sfxVolume\":0.65,\"musicPercent\":null,\"musicVolume\":0.25}");
        assertNotNull(fallbackFloat);
        assertEquals(65, fallbackFloat.sfxPercent);
        assertEquals(25, fallbackFloat.musicPercent);
    }

    @Test
    public void adjustPercentHandlesExtremeDeltasWithoutIntegerOverflow() {
        AudioPreferences highSfx = AudioPreferences.DEFAULT.adjustSfxPercent(Integer.MAX_VALUE);
        assertEquals(AudioPreferences.MAX_PERCENT, highSfx.sfxPercent);
        assertTrue(highSfx.sfx);
        assertFalse(highSfx.muted);

        AudioPreferences lowSfx = AudioPreferences.DEFAULT.adjustSfxPercent(Integer.MIN_VALUE);
        assertEquals(AudioPreferences.MIN_PERCENT, lowSfx.sfxPercent);
        assertFalse(lowSfx.sfx);
        assertEquals(0f, lowSfx.effectiveSfxGain(), 0.0001f);

        AudioPreferences highMusic = AudioPreferences.DEFAULT.adjustMusicPercent(Integer.MAX_VALUE);
        assertEquals(AudioPreferences.MAX_PERCENT, highMusic.musicPercent);
        assertTrue(highMusic.music);

        AudioPreferences lowMusic = AudioPreferences.DEFAULT.adjustMusicPercent(Integer.MIN_VALUE);
        assertEquals(AudioPreferences.MIN_PERCENT, lowMusic.musicPercent);
        assertFalse(lowMusic.music);
        assertEquals(0f, lowMusic.effectiveMusicGain(), 0.0001f);
    }

    @Test
    public void toggleMutedAndWithVolumesMaintainConsistentChannelState() {
        AudioPreferences toggled = AudioPreferences.DEFAULT.toggleMuted();
        assertTrue(toggled.muted);
        assertTrue(toggled.isSilent());

        AudioPreferences unmuted = toggled.toggleMuted();
        assertFalse(unmuted.muted);
        assertTrue(unmuted.sfx);
        assertTrue(unmuted.music);
        assertTrue(unmuted.isAudible());

        AudioPreferences zeroedWhileMuted = toggled.withVolumes(-5, 0);
        assertTrue(zeroedWhileMuted.muted);
        assertEquals(0, zeroedWhileMuted.sfxPercent);
        assertEquals(0, zeroedWhileMuted.musicPercent);
        assertFalse(zeroedWhileMuted.sfx);
        assertFalse(zeroedWhileMuted.music);

        AudioPreferences raisedWhileMuted = toggled.withVolumes(120, -10);
        assertFalse(raisedWhileMuted.muted);
        assertEquals(100, raisedWhileMuted.sfxPercent);
        assertEquals(0, raisedWhileMuted.musicPercent);
        assertTrue(raisedWhileMuted.sfx);
        assertFalse(raisedWhileMuted.music);
    }

    @Test
    public void withSfxEnabledAndWithMusicEnabledAutoMuteWhenLastChannelTurnsOff() {
        AudioPreferences sfxOff = AudioPreferences.DEFAULT.withSfxEnabled(false);
        assertFalse(sfxOff.muted);
        assertFalse(sfxOff.sfx);
        assertTrue(sfxOff.music);

        AudioPreferences bothOff = sfxOff.withMusicEnabled(false);
        assertTrue(bothOff.muted);
        assertFalse(bothOff.sfx);
        assertFalse(bothOff.music);
        assertTrue(bothOff.isSilent());

        AudioPreferences musicBackOn = bothOff.withMusicEnabled(true);
        assertFalse(musicBackOn.muted);
        assertTrue(musicBackOn.music);
        assertFalse(musicBackOn.sfx);
    }

    @Test
    public void reducedMotionSuppressionFlagAndNullContextPersistenceAreSafe() throws Exception {
        assertFalse(AudioPreferences.DEFAULT.isMusicSuppressedByReducedMotion());
        AudioPreferences reduced = AudioPreferences.DEFAULT.withReducedMotion(true);
        assertTrue(reduced.isMusicSuppressedByReducedMotion());
        assertFalse(reduced.withMuted(true).isMusicSuppressedByReducedMotion());
        assertFalse(reduced.withMusicPercent(0).isMusicSuppressedByReducedMotion());

        AudioPreferences muted = AudioPreferences.DEFAULT.withMuted(true).withHaptics(false).withCaptions(true);
        JSONObject web = muted.toWebPrefsJson();
        assertFalse(web.getBoolean("sfx"));
        assertFalse(web.getBoolean("music"));
        assertFalse(web.getBoolean("haptics"));
        assertTrue(web.getBoolean("captions"));

        assertTrue(muted.toString().contains("muted=true"));
        assertEquals(AudioPreferences.DEFAULT, AudioPreferences.load(null));
        AudioPreferences.save(null, muted);
        AudioPreferences.save(null, null);
    }
}
