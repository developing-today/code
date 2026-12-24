package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.*;

public final class LaunchpadAudioHelpersTest {
    @Test
    public void normalizeCueNameHandlesCaseWhitespaceAndFallback() {
        assertEquals("score", LaunchpadAudio.normalizeCueName("  SCORE "));
        assertEquals("click", LaunchpadAudio.normalizeCueName("nonexistent"));
        assertEquals("click", LaunchpadAudio.normalizeCueName(null));
    }

    @Test
    public void toneClampingGuardsNaNAndOutOfRangeValues() {
        assertEquals(440.0, LaunchpadAudio.clampToneFrequency(Double.NaN), 1e-9);
        assertEquals(55.0, LaunchpadAudio.clampToneFrequency(10.0), 1e-9);
        assertEquals(3520.0, LaunchpadAudio.clampToneFrequency(9000.0), 1e-9);

        assertEquals(120, LaunchpadAudio.clampToneDurationMs(Double.NaN));
        assertEquals(18, LaunchpadAudio.clampToneDurationMs(0.001));
        assertEquals(450, LaunchpadAudio.clampToneDurationMs(5.0));
    }

    @Test
    public void playbackVolumeRespectsFloorCeilingAndZeroBaseGain() {
        assertEquals(0f, LaunchpadAudio.computePlaybackVolume(0f, 1.0), 1e-6f);
        assertEquals(0f, LaunchpadAudio.computePlaybackVolume(Float.NaN, 1.0), 1e-6f);
        assertEquals(0.05f, LaunchpadAudio.computePlaybackVolume(0.1f, 0.1), 1e-6f);
        assertEquals(0.5f, LaunchpadAudio.computePlaybackVolume(0.5f, Double.NaN), 1e-6f);
        assertEquals(1.0f, LaunchpadAudio.computePlaybackVolume(2.0f, 1.0), 1e-6f);
    }

    @Test
    public void musicThemeAndIntensityNormalizeSafely() {
        assertEquals("arcade", LaunchpadAudio.normalizeMusicTheme(" ARCADE "));
        assertEquals("cavern", LaunchpadAudio.normalizeMusicTheme("cavern"));
        assertEquals("harbor", LaunchpadAudio.normalizeMusicTheme("unknown"));
        assertEquals("harbor", LaunchpadAudio.normalizeMusicTheme(null));

        assertEquals(0.55, LaunchpadAudio.clampMusicIntensity(Double.NaN), 1e-9);
        assertEquals(0.1, LaunchpadAudio.clampMusicIntensity(-1.0), 1e-9);
        assertEquals(1.0, LaunchpadAudio.clampMusicIntensity(3.0), 1e-9);
    }

    @Test
    public void wavEncodingMatchesExpectedHeaderAndLength() {
        short[] pcm = LaunchpadAudio.synthesizeCue("coin");
        byte[] wav = LaunchpadAudio.encodeWav(pcm);
        assertEquals(LaunchpadAudio.wavByteLength(pcm.length), wav.length);
        assertEquals('R', wav[0]);
        assertEquals('I', wav[1]);
        assertEquals('F', wav[2]);
        assertEquals('F', wav[3]);
        assertEquals('W', wav[8]);
        assertEquals('A', wav[9]);
        assertEquals('V', wav[10]);
        assertEquals('E', wav[11]);
    }
}
