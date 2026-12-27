package today.developing.id.launchpad;

import org.junit.Test;

import java.util.ArrayList;
import java.util.List;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotEquals;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

public final class TiltSensor1045zTest {

    private static final class StubSource implements TiltSensor.Source {
        boolean isAvailable = true;
        boolean acceptStart = true;
        int startCalls;
        int stopCalls;
        TiltSensor lastSink;

        @Override public boolean available() { return isAvailable; }

        @Override public boolean start(TiltSensor sink) {
            startCalls++;
            lastSink = sink;
            return acceptStart;
        }

        @Override public void stop() {
            stopCalls++;
        }
    }

    private static final class RecordingListener implements TiltSensor.Listener {
        final List<TiltSensor.Sample> samples = new ArrayList<>();
        int discontinuities;

        @Override public void onSample(TiltSensor.Sample sample) {
            samples.add(sample);
        }

        @Override public void onDiscontinuity() {
            discontinuities++;
        }
    }

    @Test(expected = IllegalArgumentException.class)
    public void constructorRejectsNullSource() {
        new TiltSensor(null);
    }

    @Test
    public void sampleValueEqualityHashCodeAndToString() {
        TiltSensor.Sample a = new TiltSensor.Sample(0.25, -0.5, 1.0, 42L);
        TiltSensor.Sample b = new TiltSensor.Sample(0.25, -0.5, 1.0, 42L);
        TiltSensor.Sample diffAxis = new TiltSensor.Sample(0.25, -0.5, 1.5, 42L);
        TiltSensor.Sample diffTime = new TiltSensor.Sample(0.25, -0.5, 1.0, 43L);
        TiltSensor.Sample posZero = new TiltSensor.Sample(0.0, 0.0, 0.0, 0L);
        TiltSensor.Sample negZero = new TiltSensor.Sample(-0.0, 0.0, 0.0, 0L);

        assertEquals(a, b);
        assertEquals(a.hashCode(), b.hashCode());
        assertNotEquals(a, diffAxis);
        assertNotEquals(a, diffTime);
        assertNotEquals(a, null);
        assertNotEquals(a, "not-a-sample");
        assertNotEquals(posZero, negZero);
        assertEquals("Sample(0.25, -0.5, 1.0 rad/s @ 42 us)", a.toString());
    }

    @Test
    public void normalizeRejectsInvalidReadingsAndTruncatesSubMicrosecondNanos() {
        assertNull(TiltSensor.normalize(null, 1_000L, 1_000L));
        assertNull(TiltSensor.normalize(new float[]{1f, 2f}, 2_000L, 1_000L));
        assertNull(TiltSensor.normalize(new float[]{Float.NaN, 0f, 0f}, 2_000L, 1_000L));
        assertNull(TiltSensor.normalize(new float[]{0f, Float.POSITIVE_INFINITY, 0f}, 2_000L, 1_000L));
        assertNull(TiltSensor.normalize(new float[]{0f, 0f, Float.NEGATIVE_INFINITY}, 2_000L, 1_000L));
        assertNull(TiltSensor.normalize(new float[]{0f, 0f, 0f}, 999L, 1_000L));

        TiltSensor.Sample atZero = TiltSensor.normalize(new float[]{0.5f, -0.25f, 1.25f, 99f}, 1_000L, 1_000L);
        assertNotNull(atZero);
        assertEquals(0.5, atZero.xRadS, 1e-6);
        assertEquals(-0.25, atZero.yRadS, 1e-6);
        assertEquals(1.25, atZero.zRadS, 1e-6);
        assertEquals(0L, atZero.elapsedSinceActivationUs);

        TiltSensor.Sample truncated = TiltSensor.normalize(new float[]{0f, 0f, 0f}, 5_999L, 1_000L);
        assertNotNull(truncated);
        assertEquals(4L, truncated.elapsedSinceActivationUs);
    }

    @Test
    public void activationStatesAndIdempotentStopBehavior() {
        StubSource source = new StubSource();
        source.isAvailable = false;
        TiltSensor sensor = new TiltSensor(source);
        RecordingListener listener = new RecordingListener();
        sensor.addListener(listener);

        assertEquals(TiltSensor.Activation.UNAVAILABLE, sensor.activate(1_000L));
        assertFalse(sensor.isActive());
        assertEquals(0, source.startCalls);

        source.isAvailable = true;
        source.acceptStart = false;
        assertEquals(TiltSensor.Activation.REFUSED, sensor.activate(2_000L));
        assertFalse(sensor.isActive());
        assertEquals(1, source.startCalls);

        source.acceptStart = true;
        assertEquals(TiltSensor.Activation.ACTIVE, sensor.activate(3_000L));
        assertTrue(sensor.isActive());
        assertEquals(2, source.startCalls);

        // Re-activating while active is a no-op.
        assertEquals(TiltSensor.Activation.ACTIVE, sensor.activate(9_000L));
        assertEquals(2, source.startCalls);

        sensor.stop();
        assertFalse(sensor.isActive());
        assertEquals(1, source.stopCalls);
        assertEquals(1, listener.discontinuities);

        // Stopping when already inactive is a no-op.
        sensor.stop();
        assertEquals(1, source.stopCalls);
        assertEquals(1, listener.discontinuities);
    }

    @Test
    public void deliverHandlesDuplicatesBackwardClockStepAndReentrantListenerRemoval() {
        StubSource source = new StubSource();
        TiltSensor sensor = new TiltSensor(source);
        RecordingListener primary = new RecordingListener();
        sensor.addListener(null);
        sensor.addListener(primary);
        sensor.addListener(primary); // deduplicated

        // Ignored while inactive.
        sensor.deliver(new float[]{1f, 0f, 0f}, 2_000L);
        assertTrue(primary.samples.isEmpty());
        assertEquals(0, primary.discontinuities);

        assertEquals(TiltSensor.Activation.ACTIVE, sensor.activate(10_000L));

        // First valid sample at +5 us.
        sensor.deliver(new float[]{0.1f, 0.2f, 0.3f}, 15_000L);
        assertEquals(1, primary.samples.size());
        assertEquals(5L, primary.samples.get(0).elapsedSinceActivationUs);

        // Same-microsecond duplicate (+5.9 us -> 5 us) is silently dropped.
        sensor.deliver(new float[]{0.4f, 0.5f, 0.6f}, 15_900L);
        assertEquals(1, primary.samples.size());
        assertEquals(0, primary.discontinuities);

        // Non-finite reading triggers discontinuity without resetting valid progression.
        sensor.deliver(new float[]{Float.NaN, 0f, 0f}, 20_000L);
        assertEquals(1, primary.discontinuities);

        // Clock step backwards (+2 us < +5 us) resets lastElapsedUs to 2 and fires discontinuity.
        sensor.deliver(new float[]{0.7f, 0.8f, 0.9f}, 12_000L);
        assertEquals(1, primary.samples.size());
        assertEquals(2, primary.discontinuities);

        // A subsequent sample strictly after the reset (+3 us) flows normally.
        final List<TiltSensor.Sample> selfRemovingHits = new ArrayList<>();
        TiltSensor.Listener selfRemoving = new TiltSensor.Listener() {
            @Override public void onSample(TiltSensor.Sample sample) {
                selfRemovingHits.add(sample);
                sensor.removeListener(this);
            }
            @Override public void onDiscontinuity() {}
        };
        sensor.addListener(selfRemoving);

        sensor.deliver(new float[]{1.0f, 0f, 0f}, 13_000L);
        sensor.deliver(new float[]{2.0f, 0f, 0f}, 14_000L);
        assertEquals(3, primary.samples.size());
        assertEquals(3L, primary.samples.get(1).elapsedSinceActivationUs);
        assertEquals(4L, primary.samples.get(2).elapsedSinceActivationUs);
        assertEquals(1, selfRemovingHits.size());
    }
}
