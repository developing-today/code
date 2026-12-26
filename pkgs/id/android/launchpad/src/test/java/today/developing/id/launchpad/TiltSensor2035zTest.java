package today.developing.id.launchpad;

import org.junit.Test;

import java.util.ArrayList;
import java.util.List;

import static org.junit.Assert.*;

/**
 * Unit tests for {@link TiltSensor} explicit activation lifecycle,
 * sample normalization, clock monotonicity, and listener isolation.
 */
public final class TiltSensor2035zTest {
    private static final class FakeSource implements TiltSensor.Source {
        boolean isAvailable = true;
        boolean allowStart = true;
        int startCalls;
        int stopCalls;
        TiltSensor boundSink;

        @Override
        public boolean available() {
            return isAvailable;
        }

        @Override
        public boolean start(TiltSensor sink) {
            startCalls++;
            boundSink = sink;
            return allowStart;
        }

        @Override
        public void stop() {
            stopCalls++;
        }
    }

    private static final class RecordingListener implements TiltSensor.Listener {
        final List<TiltSensor.Sample> samples = new ArrayList<TiltSensor.Sample>();
        int discontinuities;

        @Override
        public void onSample(TiltSensor.Sample sample) {
            samples.add(sample);
        }

        @Override
        public void onDiscontinuity() {
            discontinuities++;
        }
    }

    @Test(expected = IllegalArgumentException.class)
    public void constructorRejectsNullSource() {
        new TiltSensor(null);
    }

    @Test
    public void activationHandlesUnavailableRefusedAndIdempotentActive() {
        FakeSource source = new FakeSource();
        source.isAvailable = false;
        TiltSensor sensor = new TiltSensor(source);

        assertEquals(TiltSensor.Activation.UNAVAILABLE, sensor.activate(1_000L));
        assertFalse(sensor.isActive());
        assertEquals(0, source.startCalls);

        source.isAvailable = true;
        source.allowStart = false;
        assertEquals(TiltSensor.Activation.REFUSED, sensor.activate(2_000L));
        assertFalse(sensor.isActive());
        assertEquals(1, source.startCalls);

        source.allowStart = true;
        assertEquals(TiltSensor.Activation.ACTIVE, sensor.activate(3_000L));
        assertTrue(sensor.isActive());
        assertSame(sensor, source.boundSink);
        assertEquals(2, source.startCalls);

        // Second activate while active is a no-op.
        assertEquals(TiltSensor.Activation.ACTIVE, sensor.activate(9_000L));
        assertEquals(2, source.startCalls);
    }

    @Test
    public void normalizeRejectsInvalidAxesNonFiniteRatesAndPreActivationTimestamps() {
        assertNull(TiltSensor.normalize(null, 5_000L, 1_000L));
        assertNull(TiltSensor.normalize(new float[]{0.1f, 0.2f}, 5_000L, 1_000L));
        assertNull(TiltSensor.normalize(new float[]{Float.NaN, 0f, 0f}, 5_000L, 1_000L));
        assertNull(TiltSensor.normalize(new float[]{0f, Float.POSITIVE_INFINITY, 0f}, 5_000L, 1_000L));
        assertNull(TiltSensor.normalize(new float[]{0f, 0f, Float.NEGATIVE_INFINITY}, 5_000L, 1_000L));
        assertNull(TiltSensor.normalize(new float[]{0f, 0f, 0f}, 999L, 1_000L));

        TiltSensor.Sample ok = TiltSensor.normalize(new float[]{0.5f, -0.25f, 1.25f, 99f}, 6_500L, 1_000L);
        assertNotNull(ok);
        assertEquals(0.5, ok.xRadS, 1e-6);
        assertEquals(-0.25, ok.yRadS, 1e-6);
        assertEquals(1.25, ok.zRadS, 1e-6);
        assertEquals(5L, ok.elapsedSinceActivationUs);
    }

    @Test
    public void deliverEnforcesMonotonicitySuppressesDuplicatesAndResetsOnBackwardClock() {
        FakeSource source = new FakeSource();
        TiltSensor sensor = new TiltSensor(source);
        RecordingListener listener = new RecordingListener();
        sensor.addListener(listener);
        sensor.addListener(listener); // deduplicated
        sensor.addListener(null);

        // Inactive deliveries are ignored without discontinuity.
        sensor.deliver(new float[]{1f, 2f, 3f}, 10_000L);
        assertTrue(listener.samples.isEmpty());
        assertEquals(0, listener.discontinuities);

        assertEquals(TiltSensor.Activation.ACTIVE, sensor.activate(10_000L));
        sensor.deliver(new float[]{0.1f, 0.2f, 0.3f}, 10_000L); // 0 us
        sensor.deliver(new float[]{0.4f, 0.5f, 0.6f}, 10_500L); // still 0 us -> suppressed
        sensor.deliver(new float[]{0.7f, 0.8f, 0.9f}, 25_000L); // 15 us
        assertEquals(2, listener.samples.size());
        assertEquals(0L, listener.samples.get(0).elapsedSinceActivationUs);
        assertEquals(15L, listener.samples.get(1).elapsedSinceActivationUs);
        assertEquals(0, listener.discontinuities);

        // Non-finite sample triggers discontinuity.
        sensor.deliver(new float[]{Float.NaN, 0f, 0f}, 30_000L);
        assertEquals(1, listener.discontinuities);

        // Clock step backwards resets run and emits discontinuity.
        sensor.deliver(new float[]{0.2f, 0.2f, 0.2f}, 20_000L); // 10 us < 15 us
        assertEquals(2, listener.discontinuities);
        assertEquals(2, listener.samples.size());

        // Subsequent sample after reset (12 us > 10 us) resumes delivery.
        sensor.deliver(new float[]{0.3f, 0.3f, 0.3f}, 22_000L);
        assertEquals(3, listener.samples.size());
        assertEquals(12L, listener.samples.get(2).elapsedSinceActivationUs);

        sensor.stop();
        assertFalse(sensor.isActive());
        assertEquals(1, source.stopCalls);
        assertEquals(3, listener.discontinuities);

        // Stopping when already inactive is a no-op.
        sensor.stop();
        assertEquals(1, source.stopCalls);
        assertEquals(3, listener.discontinuities);
    }

    @Test
    public void listenerRemovalDuringCallbackAndSampleValueSemanticsWorkCleanly() {
        FakeSource source = new FakeSource();
        TiltSensor sensor = new TiltSensor(source);
        final int[] calls = {0};
        final TiltSensor.Listener[] holder = new TiltSensor.Listener[1];
        holder[0] = new TiltSensor.Listener() {
            @Override
            public void onSample(TiltSensor.Sample sample) {
                calls[0]++;
                sensor.removeListener(holder[0]);
            }

            @Override
            public void onDiscontinuity() {
                calls[0]++;
            }
        };
        sensor.addListener(holder[0]);
        assertEquals(TiltSensor.Activation.ACTIVE, sensor.activate(0L));
        sensor.deliver(new float[]{0f, 0f, 1f}, 2_000L);
        sensor.deliver(new float[]{0f, 0f, 2f}, 4_000L);
        assertEquals(1, calls[0]);

        TiltSensor.Sample s1 = new TiltSensor.Sample(1.0, -2.0, 3.0, 42L);
        TiltSensor.Sample s2 = new TiltSensor.Sample(1.0, -2.0, 3.0, 42L);
        TiltSensor.Sample s3 = new TiltSensor.Sample(1.0, -2.0, 3.0, 43L);
        assertEquals(s1, s2);
        assertEquals(s1.hashCode(), s2.hashCode());
        assertNotEquals(s1, s3);
        assertNotEquals(s1, "not-a-sample");
        assertTrue(s1.toString().contains("42 us"));
    }
}
