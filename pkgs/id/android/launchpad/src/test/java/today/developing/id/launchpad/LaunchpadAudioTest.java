package today.developing.id.launchpad;

import org.junit.Test;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.util.Set;

import static org.junit.Assert.*;

public class LaunchpadAudioTest {
    @Test public void allNamedCuesSynthesizeBoundedNonSilentPcmWithSmoothEdges() {
        Set<String> names = LaunchpadAudio.cueNames();
        assertEquals(25, names.size());
        for (String name : names) {
            short[] pcm = LaunchpadAudio.synthesizeCue(name);
            assertTrue("cue too short: " + name, pcm.length >= 128);
            int peak = 0;
            for (short s : pcm) {
                assertTrue("out of bounds sample for " + name + ": " + s, s >= -32_000 && s <= 32_000);
                peak = Math.max(peak, Math.abs(s));
            }
            assertTrue("cue silent: " + name, peak > 1_000);
            assertEquals("attack starts at zero: " + name, 0, pcm[0]);
            assertTrue("release ends near zero: " + name, Math.abs(pcm[pcm.length - 1]) < 250);
        }
    }

    @Test public void encodeWavWritesValidRiffPcmHeaderAndLengths() {
        short[] pcm = LaunchpadAudio.synthesizeCue("win");
        byte[] wav = LaunchpadAudio.encodeWav(pcm);
        int dataBytes = pcm.length * 2;
        assertEquals(44 + dataBytes, wav.length);

        assertEquals("RIFF", new String(wav, 0, 4, StandardCharsets.US_ASCII));
        assertEquals("WAVE", new String(wav, 8, 4, StandardCharsets.US_ASCII));
        assertEquals("fmt ", new String(wav, 12, 4, StandardCharsets.US_ASCII));
        assertEquals("data", new String(wav, 36, 4, StandardCharsets.US_ASCII));

        ByteBuffer bb = ByteBuffer.wrap(wav).order(ByteOrder.LITTLE_ENDIAN);
        assertEquals(36 + dataBytes, bb.getInt(4));
        assertEquals(16, bb.getInt(16));
        assertEquals((short) 1, bb.getShort(20)); // PCM
        assertEquals((short) 1, bb.getShort(22)); // mono
        assertEquals(22_050, bb.getInt(24));
        assertEquals(44_100, bb.getInt(28));
        assertEquals((short) 2, bb.getShort(32));
        assertEquals((short) 16, bb.getShort(34));
        assertEquals(dataBytes, bb.getInt(40));
    }

    @Test public void synthesizeMusicFrameRendersAllThemesAndRespectsZeroGain() {
        short[] frame = new short[1024];
        for (String theme : new String[]{"harbor", "arcade", "cavern", "parlor"}) {
            double[] phases = {0.0, 0.0, 0.0};
            LaunchpadAudio.synthesizeMusicFrame(frame, 0L, theme, 0.75, 0.25f, phases);
            int peak = 0;
            for (short s : frame) {
                assertTrue("music sample out of bounds for " + theme + ": " + s, s >= -32_000 && s <= 32_000);
                peak = Math.max(peak, Math.abs(s));
            }
            assertTrue("theme silent: " + theme, peak > 200);
        }

        double[] zeroPhases = {0.0, 0.0, 0.0};
        LaunchpadAudio.synthesizeMusicFrame(frame, 0L, "harbor", 0.75, 0f, zeroPhases);
        for (short s : frame) {
            assertEquals(0, s);
        }
    }

    @Test public void synthesizeMusicFrameGuardsNonFiniteInputsNegativeIndexAndNullPhases() {
        short[] frame = new short[256];
        java.util.Arrays.fill(frame, (short) 123);
        LaunchpadAudio.synthesizeMusicFrame(frame, 0L, "harbor", 0.5, Float.NaN, null);
        for (short s : frame) {
            assertEquals(0, s);
        }

        LaunchpadAudio.synthesizeMusicFrame(frame, -10_000L, null, Double.NaN, 0.25f, null);
        int peak = 0;
        for (short s : frame) {
            assertTrue("sample out of bounds: " + s, s >= -32_000 && s <= 32_000);
            peak = Math.max(peak, Math.abs(s));
        }
        assertTrue("negative start index with NaN intensity should render audible fallback", peak > 100);
    }

    @Test public void encodeWavHandlesNullPcmAndSynthesizeCueNormalizesCase() {
        byte[] emptyWav = LaunchpadAudio.encodeWav(null);
        assertEquals(44, emptyWav.length);
        assertEquals("RIFF", new String(emptyWav, 0, 4, StandardCharsets.US_ASCII));
        assertEquals("WAVE", new String(emptyWav, 8, 4, StandardCharsets.US_ASCII));

        short[] lower = LaunchpadAudio.synthesizeCue("score");
        short[] mixed = LaunchpadAudio.synthesizeCue("  SCORE  ");
        assertArrayEquals(lower, mixed);
    }
}
