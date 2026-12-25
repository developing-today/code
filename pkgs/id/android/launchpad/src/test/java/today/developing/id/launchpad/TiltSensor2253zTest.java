package today.developing.id.launchpad;

import org.junit.Test;

import java.util.ArrayList;
import java.util.List;

import static org.junit.Assert.*;

public class TiltSensor2253zTest {
    private static final class FakeSource implements TiltSensor.Source {
        boolean available = true;
        boolean allowStart = true;
        int startCalls;
        int stopCalls;

        @Override public boolean available() {
            return available;
        }

        @Override public boolean start(TiltSensor sink) {
            startCalls++;
            return allowStart;
        }

        @Override public void stop() {
            stopCalls++;
        }
    }

    @Test(expected = IllegalArgumentException.class)
    public void constructorRejectsNullSource() {
        new TiltSensor(null);
    }

    @Test public void normalizeRejectsInvalidInputsAndConvertsMonotonicMicros() {
        assertNull(TiltSensor.normalize(null, 5_000L, 1_000L));
        assertNull(TiltSensor.normalize(new float[]{0.1f, 0.2f}, 5_000L, 1_000L));
        assertNull(TiltSensor.normalize(new float[]{Float.NaN, 0f, 0f}, 5_000L, 1_000L));
        assertNull(TiltSensor.normalize(new float[]{0f, Float.POSITIVE_INFINITY, 0f}, 5_000L, 1_000L));
        assertNull(TiltSensor.normalize(new float[]{0f, 0f, Float.NEGATIVE_INFINITY}, 5_000L, 1_000L));
        assertNull(TiltSensor.normalize(new float[]{0f, 0f, 0f}, 999L, 1_000L));

        TiltSensor.Sample atZero = TiltSensor.normalize(new float[]{1.0f, -2.0f, 0.5f}, 1_000L, 1_000L);
        assertNotNull(atZero);
        assertEquals(0L, atZero.elapsedSinceActivationUs);

        TiltSensor.Sample later = TiltSensor.normalize(new float[]{1.0f, -2.0f, 0.5f}, 12_999L, 1_000L);
        assertNotNull(later);
        assertEquals(11L, later.elapsedSinceActivationUs);
        assertEquals(later, new TiltSensor.Sample(1.0f, -2.0f, 0.5f, 11L));
        assertEquals(later.hashCode(), new TiltSensor.Sample(1.0f, -2.0f, 0.5f, 11L).hashCode());
        assertTrue(later.toString().contains("11 us"));
    }

    @Test public void activateHandlesUnavailableRefusedAndIdempotentActive() {
        FakeSource source = new FakeSource();
        TiltSensor sensor = new TiltSensor(source);

        source.available = false;
        assertEquals(TiltSensor.Activation.UNAVAILABLE, sensor.activate(10_000L));
        assertFalse(sensor.isActive());
        assertEquals(0, source.startCalls);

        source.available = true;
        source.allowStart = false;
        assertEquals(TiltSensor.Activation.REFUSED, sensor.activate(10_000L));
        assertFalse(sensor.isActive());
        assertEquals(1, source.startCalls);

        source.allowStart = true;
        assertEquals(TiltSensor.Activation.ACTIVE, sensor.activate(10_000L));
        assertTrue(sensor.isActive());
        assertEquals(TiltSensor.Activation.ACTIVE, sensor.activate(20_000L));
        assertEquals(2, source.startCalls);
    }

    @Test public void deliverDeduplicatesListenersSkipsSameInstantAndSignalsDiscontinuities() {
        FakeSource source = new FakeSource();
        TiltSensor sensor = new TiltSensor(source);
        List<TiltSensor.Sample> samples = new ArrayList<>();
        int[] discontinuities = new int[]{0};
        TiltSensor.Listener listener = new TiltSensor.Listener() {
            @Override public void onSample(TiltSensor.Sample sample) {
                samples.add(sample);
            }

            @Override public void onDiscontinuity() {
                discontinuities[0]++;
            }
        };
        sensor.addListener(listener);
        sensor.addListener(listener);
        sensor.addListener(null);

        // Inactive delivery is ignored.
        sensor.deliver(new float[]{1f, 2f, 3f}, 10_000L);
        assertTrue(samples.isEmpty());
        assertEquals(0, discontinuities[0]);

        assertEquals(TiltSensor.Activation.ACTIVE, sensor.activate(10_000L));
        sensor.deliver(new float[]{0.5f, 0.25f, -0.5f}, 15_000L);
        // Same microsecond instant carries no new motion.
        sensor.deliver(new float[]{0.9f, 0.9f, 0.9f}, 15_500L);
        assertEquals(1, samples.size());
        assertEquals(5L, samples.get(0).elapsedSinceActivationUs);
        assertEquals(0, discontinuities[0]);

        // Clock step backwards signals discontinuity.
        sensor.deliver(new float[]{0.1f, 0.2f, 0.3f}, 12_000L);
        assertEquals(1, discontinuities[0]);

        // Non-finite reading signals discontinuity.
        sensor.deliver(new float[]{Float.NaN, 0f, 0f}, 20_000L);
        assertEquals(2, discontinuities[0]);

        // Stop signals discontinuity once; second stop is a no-op.
        sensor.stop();
        sensor.stop();
        assertFalse(sensor.isActive());
        assertEquals(1, source.stopCalls);
        assertEquals(3, discontinuities[0]);

        sensor.removeListener(listener);
        assertEquals(TiltSensor.Activation.ACTIVE, sensor.activate(30_000L));
        sensor.deliver(new float[]{0.1f, 0.1f, 0.1f}, 35_000L);
        assertEquals(1, samples.size());
    }
}
