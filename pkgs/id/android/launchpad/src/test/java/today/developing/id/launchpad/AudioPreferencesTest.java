package today.developing.id.launchpad;

import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.*;

public class AudioPreferencesTest {
    @Test public void defaultsAndJsonRoundTripPreserveBoundedValues() throws Exception {
        String encoded = AudioPreferences.DEFAULT.encode();
        AudioPreferences restored = AudioPreferences.decode(encoded);
        assertNotNull(restored);
        assertFalse(restored.muted);
        assertTrue(restored.sfx);
        assertTrue(restored.music);
        assertEquals(72, restored.sfxPercent);
        assertEquals(42, restored.musicPercent);
        assertTrue(restored.haptics);
        assertFalse(restored.captions);
        assertFalse(restored.reducedMotion);

        JSONObject webJson = restored.toWebPrefsJson();
        assertEquals(0.72, webJson.getDouble("sfxVolume"), 0.001);
        assertEquals(0.42, webJson.getDouble("musicVolume"), 0.001);
    }

    @Test public void decodesWebPreferencesAndClampsOutOfRangeValues() {
        AudioPreferences parsed = AudioPreferences.decode(
                "{\"sfx\":false,\"music\":true,\"sfxVolume\":1.8,\"musicVolume\":-0.2,\"haptics\":false,\"captions\":true}");
        assertNotNull(parsed);
        assertFalse(parsed.sfx);
        assertTrue(parsed.music);
        assertEquals(100, parsed.sfxPercent);
        assertEquals(0, parsed.musicPercent);
        assertFalse(parsed.muted);
        assertEquals(0f, parsed.effectiveSfxGain(), 0.001f);
        assertFalse(parsed.haptics);
        assertTrue(parsed.captions);

        AudioPreferences bothOff = AudioPreferences.decode("{\"sfx\":false,\"music\":false}");
        assertNotNull(bothOff);
        assertTrue(bothOff.muted);
        assertEquals(0f, bothOff.effectiveSfxGain(), 0.001f);
        assertEquals(0f, bothOff.effectiveMusicGain(), 0.001f);
    }

    @Test public void reducedMotionSilencesBackgroundMusicWhileKeepingExplicitSfx() {
        AudioPreferences prefs = AudioPreferences.DEFAULT.withReducedMotion(true);
        assertEquals(0f, prefs.effectiveMusicGain(), 0.001f);
        assertEquals(0.72f, prefs.effectiveSfxGain(), 0.001f);
    }

    @Test public void rejectsEmptyOrOversizePayloads() {
        assertNull(AudioPreferences.decode(null));
        assertNull(AudioPreferences.decode("null"));
        assertNull(AudioPreferences.decode(""));
        assertNull(AudioPreferences.decode("{bad"));
        assertNull(AudioPreferences.decode("{\"sfx\":\"" + "x".repeat(600) + "\"}"));
    }

    @Test public void raisingMusicOrSfxPercentUnmutesSymmetrically() {
        AudioPreferences muted = AudioPreferences.DEFAULT.withMuted(true);
        assertTrue(muted.muted);
        assertEquals(0f, muted.effectiveMusicGain(), 0.001f);

        AudioPreferences unmutedMusic = muted.withMusicPercent(55);
        assertFalse(unmutedMusic.muted);
        assertTrue(unmutedMusic.music);
        assertEquals(55, unmutedMusic.musicPercent);
        assertEquals(0.55f, unmutedMusic.effectiveMusicGain(), 0.001f);

        AudioPreferences stillMutedAtZero = muted.withMusicPercent(0);
        assertTrue(stillMutedAtZero.muted);
        assertFalse(stillMutedAtZero.music);
    }

    @Test public void nonBooleanJsonFieldsFallBackToDefaultsInsteadOfCoercingToFalse() {
        AudioPreferences parsed = AudioPreferences.decode(
                "{\"sfx\":null,\"music\":\"yes\",\"muted\":\"false\",\"haptics\":1,\"captions\":{},\"reducedMotion\":[]}");
        assertNotNull(parsed);
        assertEquals(AudioPreferences.DEFAULT.sfx, parsed.sfx);
        assertEquals(AudioPreferences.DEFAULT.music, parsed.music);
        assertFalse(parsed.muted);
        assertEquals(AudioPreferences.DEFAULT.haptics, parsed.haptics);
        assertEquals(AudioPreferences.DEFAULT.captions, parsed.captions);
        assertEquals(AudioPreferences.DEFAULT.reducedMotion, parsed.reducedMotion);
    }

    @Test public void valueSemanticsAndChannelTogglesMatchEffectiveAudibility() {
        AudioPreferences roundTrip = AudioPreferences.decode(AudioPreferences.DEFAULT.encode());
        assertEquals(AudioPreferences.DEFAULT, roundTrip);
        assertEquals(AudioPreferences.DEFAULT.hashCode(), roundTrip.hashCode());
        assertTrue(AudioPreferences.DEFAULT.isDefault());
        assertTrue(AudioPreferences.DEFAULT.isAudible());
        assertTrue(AudioPreferences.DEFAULT.toString().contains("sfxPercent=72"));

        AudioPreferences muted = AudioPreferences.DEFAULT.withMuted(true);
        assertFalse(muted.isDefault());
        assertFalse(muted.isAudible());

        AudioPreferences sfxOnly = muted.withSfxEnabled(true).withMusicEnabled(false);
        assertFalse(sfxOnly.muted);
        assertTrue(sfxOnly.sfx);
        assertFalse(sfxOnly.music);
        assertTrue(sfxOnly.isAudible());

        AudioPreferences bothDisabled = sfxOnly.withSfxEnabled(false);
        assertTrue(bothDisabled.muted);
        assertFalse(bothDisabled.isAudible());

        AudioPreferences reEnabledMusic = bothDisabled.withMusicEnabled(true);
        assertFalse(reEnabledMusic.muted);
        assertTrue(reEnabledMusic.music);
        assertTrue(reEnabledMusic.isAudible());
        assertFalse(reEnabledMusic.withReducedMotion(true).isAudible());
    }
}
