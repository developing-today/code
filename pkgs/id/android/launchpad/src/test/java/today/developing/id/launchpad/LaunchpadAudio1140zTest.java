package today.developing.id.launchpad;

import org.junit.Test;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.Arrays;
import java.util.Set;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

public final class LaunchpadAudio1140zTest {

    @Test
    public void cueCatalogHas25UnmodifiableCuesWithBoundedPcmAndWavLength() {
        Set<String> names = LaunchpadAudio.cueNames();
        assertEquals(25, names.size());
        try {
            names.add("invalid");
            fail("cueNames() must be unmodifiable");
        } catch (UnsupportedOperationException expected) {
            // Expected unmodifiable set.
        }

        for (String cue : names) {
            assertEquals(cue, LaunchpadAudio.normalizeCueName("  " + cue.toUpperCase() + "  "));
            short[] pcm = LaunchpadAudio.synthesizeCue(cue);
            assertTrue("cue " + cue + " should produce at least 128 samples", pcm.length >= 128);
            for (short s : pcm) {
                assertTrue("sample out of bounds for " + cue, s >= -32_000 && s <= 32_000);
            }
            byte[] wav = LaunchpadAudio.encodeWav(pcm);
            assertEquals(LaunchpadAudio.wavByteLength(pcm.length), wav.length);
        }
    }

    @Test
    public void parseWaveTypeAndInfinityClampingReturnSafeDefaults() {
        assertEquals(0, LaunchpadAudio.parseWaveType("sine"));
        assertEquals(0, LaunchpadAudio.parseWaveType("  SINE "));
        assertEquals(2, LaunchpadAudio.parseWaveType("square"));
        assertEquals(2, LaunchpadAudio.parseWaveType(" Square "));
        assertEquals(1, LaunchpadAudio.parseWaveType("triangle"));
        assertEquals(1, LaunchpadAudio.parseWaveType("unknown"));
        assertEquals(1, LaunchpadAudio.parseWaveType(null));

        assertEquals(440.0, LaunchpadAudio.clampToneFrequency(Double.POSITIVE_INFINITY), 1e-9);
        assertEquals(440.0, LaunchpadAudio.clampToneFrequency(Double.NEGATIVE_INFINITY), 1e-9);
        assertEquals(120, LaunchpadAudio.clampToneDurationMs(Double.POSITIVE_INFINITY));
        assertEquals(120, LaunchpadAudio.clampToneDurationMs(Double.NEGATIVE_INFINITY));
        assertEquals(0.55, LaunchpadAudio.clampMusicIntensity(Double.POSITIVE_INFINITY), 1e-9);
        assertEquals(0.55, LaunchpadAudio.clampMusicIntensity(Double.NEGATIVE_INFINITY), 1e-9);
        assertEquals(0f, LaunchpadAudio.computePlaybackVolume(-0.5f, 1.0), 1e-6f);
        assertEquals(0f, LaunchpadAudio.computePlaybackVolume(Float.POSITIVE_INFINITY, 1.0), 1e-6f);
        assertEquals(0.05f, LaunchpadAudio.computePlaybackVolume(0.01f, -5.0), 1e-6f);
    }

    @Test
    public void synthesizeMusicFrameHandlesZeroGainShortPhasesAndWrapsPhases() {
        short[] frame = new short[256];
        Arrays.fill(frame, (short) 1234);
        LaunchpadAudio.synthesizeMusicFrame(frame, 0L, "arcade", 0.8, 0f, null);
        for (short s : frame) {
            assertEquals(0, s);
        }

        Arrays.fill(frame, (short) 999);
        LaunchpadAudio.synthesizeMusicFrame(frame, 0L, "cavern", 0.5, Float.NaN, new double[]{1.0});
        for (short s : frame) {
            assertEquals(0, s);
        }

        double[] phases = {0.0, 0.0, 0.0};
        LaunchpadAudio.synthesizeMusicFrame(frame, -100L, "parlor", 0.75, 0.5f, phases);
        boolean anyNonZero = false;
        for (short s : frame) {
            assertTrue(s >= -32_000 && s <= 32_000);
            if (s != 0) anyNonZero = true;
        }
        assertTrue("active music frame should contain non-zero samples", anyNonZero);
        for (double p : phases) {
            assertTrue("phase should wrap into [0, 2*pi)", p >= 0.0 && p < 2.0 * Math.PI);
        }
    }

    @Test
    public void encodeWavWritesValidPcm16MonoHeaderForNullAndCustomSamples() {
        assertEquals(44, LaunchpadAudio.wavByteLength(-10));
        byte[] emptyWav = LaunchpadAudio.encodeWav(null);
        assertEquals(44, emptyWav.length);

        short[] pcm = new short[]{0, 1024, -1024, 32000};
        byte[] wav = LaunchpadAudio.encodeWav(pcm);
        assertEquals(52, wav.length);

        ByteBuffer bb = ByteBuffer.wrap(wav).order(ByteOrder.LITTLE_ENDIAN);
        assertEquals(44, bb.getInt(4));
        assertEquals(16, bb.getInt(16));
        assertEquals((short) 1, bb.getShort(20));
        assertEquals((short) 1, bb.getShort(22));
        assertEquals(22_050, bb.getInt(24));
        assertEquals(44_100, bb.getInt(28));
        assertEquals((short) 2, bb.getShort(32));
        assertEquals((short) 16, bb.getShort(34));
        assertEquals(8, bb.getInt(40));
        assertEquals((short) 0, bb.getShort(44));
        assertEquals((short) 1024, bb.getShort(46));
        assertEquals((short) -1024, bb.getShort(48));
        assertEquals((short) 32000, bb.getShort(50));
    }
}
