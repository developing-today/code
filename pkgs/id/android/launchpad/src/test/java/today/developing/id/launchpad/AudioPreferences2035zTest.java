package today.developing.id.launchpad;

import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.*;

/**
 * Unit tests for {@link AudioPreferences} decoding boundaries, gain rules,
 * reduced-motion suppression, and fluent state transitions.
 */
public final class AudioPreferences2035zTest {
    @Test
    public void decodeRejectsNullBlankOversizedAndMalformedPayloads() {
        assertNull(AudioPreferences.decode(null));
        assertNull(AudioPreferences.decode(""));
        assertNull(AudioPreferences.decode("   \t\n  "));
        assertNull(AudioPreferences.decode("null"));
        assertNull(AudioPreferences.decode("{not-json"));
        assertNull(AudioPreferences.decode("[1,2,3]"));

        StringBuilder oversized = new StringBuilder("{\"muted\":false,\"pad\":\"");
        while (oversized.length() <= AudioPreferences.LIMIT) {
            oversized.append('a');
        }
        oversized.append("\"}");
        assertNull(AudioPreferences.decode(oversized.toString()));

        assertEquals(AudioPreferences.DEFAULT, AudioPreferences.decodeOrDefault(null));
        assertEquals(AudioPreferences.DEFAULT, AudioPreferences.decodeOrDefault("null"));
        assertEquals(AudioPreferences.DEFAULT, AudioPreferences.decodeOrDefault("{bad"));
    }

    @Test
    public void decodePrefersPercentOverFloatAndFallsBackOnNonNumericTypes() {
        AudioPreferences percentWins = AudioPreferences.decode(
                "{\"sfxPercent\":35,\"sfxVolume\":0.99,\"musicPercent\":18,\"musicVolume\":0.95}");
        assertNotNull(percentWins);
        assertEquals(35, percentWins.sfxPercent);
        assertEquals(18, percentWins.musicPercent);

        AudioPreferences fallbackDefaults = AudioPreferences.decode(
                "{\"muted\":\"yes\",\"sfx\":\"no\",\"music\":1,\"sfxPercent\":\"loud\","
                        + "\"sfxVolume\":\"high\",\"musicPercent\":null,\"haptics\":0,"
                        + "\"captions\":\"true\",\"reducedMotion\":42}");
        assertNotNull(fallbackDefaults);
        assertEquals(AudioPreferences.DEFAULT, fallbackDefaults);
        assertTrue(fallbackDefaults.isDefault());
    }

    @Test
    public void encodeAndWebJsonReflectMutedStateWhilePreservingStoredPercents() throws Exception {
        AudioPreferences muted = AudioPreferences.normalize(
                true, true, true, 150, -25, false, true, true);
        assertEquals(AudioPreferences.MAX_PERCENT, muted.sfxPercent);
        assertEquals(AudioPreferences.MIN_PERCENT, muted.musicPercent);
        assertEquals(0f, muted.effectiveSfxGain(), 0.0001f);
        assertEquals(0f, muted.effectiveMusicGain(), 0.0001f);
        assertFalse(muted.isAudible());
        assertTrue(muted.isSilent());
        assertFalse(muted.isMusicSuppressedByReducedMotion());

        JSONObject encoded = new JSONObject(muted.encode());
        assertTrue(encoded.getBoolean("muted"));
        assertFalse(encoded.getBoolean("sfx"));
        assertFalse(encoded.getBoolean("music"));
        assertEquals(100, encoded.getInt("sfxPercent"));
        assertEquals(0, encoded.getInt("musicPercent"));
        assertEquals(1.0, encoded.getDouble("sfxVolume"), 0.0001);
        assertEquals(0.0, encoded.getDouble("musicVolume"), 0.0001);

        JSONObject web = muted.toWebPrefsJson();
        assertFalse(web.has("muted"));
        assertFalse(web.getBoolean("sfx"));
        assertFalse(web.getBoolean("music"));
        assertFalse(web.getBoolean("haptics"));
        assertTrue(web.getBoolean("captions"));
        assertTrue(web.getBoolean("reducedMotion"));
    }

    @Test
    public void reducedMotionSuppressesMusicWithoutMutingSfx() {
        AudioPreferences reduced = AudioPreferences.DEFAULT.withReducedMotion(true);
        assertTrue(reduced.isMusicSuppressedByReducedMotion());
        assertEquals(0f, reduced.effectiveMusicGain(), 0.0001f);
        assertEquals(0.72f, reduced.effectiveSfxGain(), 0.0001f);
        assertTrue(reduced.isAudible());
        assertFalse(reduced.isSilent());

        AudioPreferences zeroMusic = reduced.withMusicPercent(0);
        assertFalse(zeroMusic.isMusicSuppressedByReducedMotion());
    }

    @Test
    public void fluentMutatorsClampOverflowAndMaintainMuteInvariants() {
        AudioPreferences start = AudioPreferences.DEFAULT;
        AudioPreferences maxSfx = start.adjustSfxPercent(Integer.MAX_VALUE);
        assertEquals(100, maxSfx.sfxPercent);
        assertTrue(maxSfx.sfx);

        AudioPreferences minMusic = maxSfx.adjustMusicPercent(Integer.MIN_VALUE);
        assertEquals(0, minMusic.musicPercent);
        assertFalse(minMusic.music);

        AudioPreferences muted = start.toggleMuted();
        assertTrue(muted.muted);
        assertTrue(muted.isSilent());

        AudioPreferences unmutedViaVolumes = muted.withVolumes(60, 0);
        assertFalse(unmutedViaVolumes.muted);
        assertTrue(unmutedViaVolumes.sfx);
        assertFalse(unmutedViaVolumes.music);
        assertEquals(60, unmutedViaVolumes.sfxPercent);
        assertEquals(0, unmutedViaVolumes.musicPercent);

        AudioPreferences stillMutedZero = muted.withVolumes(0, 0);
        assertTrue(stillMutedZero.muted);

        AudioPreferences onlySfx = start.withMusicEnabled(false);
        assertFalse(onlySfx.muted);
        assertFalse(onlySfx.music);
        assertTrue(onlySfx.sfx);

        AudioPreferences bothDisabled = onlySfx.withSfxEnabled(false);
        assertTrue(bothDisabled.muted);
        assertFalse(bothDisabled.sfx);
        assertFalse(bothDisabled.music);

        AudioPreferences reenabledMusic = bothDisabled.withMusicEnabled(true);
        assertFalse(reenabledMusic.muted);
        assertTrue(reenabledMusic.music);
    }

    @Test
    public void nullContextLoadSaveAndValueSemanticsAreSafe() {
        assertEquals(AudioPreferences.DEFAULT, AudioPreferences.load(null));
        AudioPreferences.save(null, AudioPreferences.DEFAULT);
        AudioPreferences.save(null, null);

        AudioPreferences a = AudioPreferences.DEFAULT.withHaptics(false).withCaptions(true);
        AudioPreferences b = AudioPreferences.DEFAULT.withHaptics(false).withCaptions(true);
        assertEquals(a, b);
        assertEquals(a.hashCode(), b.hashCode());
        assertTrue(a.toString().contains("haptics=false"));
        assertTrue(a.toString().contains("captions=true"));
    }
}
