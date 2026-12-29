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

public class TiltSensor0627zTest {
    private static final long BASE_NS = 10_000_000_000L;

    private static final class ScriptedSource implements TiltSensor.Source {
        boolean available = true;
        boolean accepts = true;
        int startCalls;
        int stopCalls;

        @Override
        public boolean available() {
            return available;
        }

        @Override
        public boolean start(TiltSensor sink) {
            startCalls++;
            return accepts;
        }

        @Override
        public void stop() {
            stopCalls++;
        }
    }

    @Test(expected = IllegalArgumentException.class)
    public void constructorRejectsNullSource() {
        new TiltSensor(null);
    }

    @Test
    public void normalizeRejectsInvalidInputsAndTruncatesSubMicrosecondNanos() {
        assertNull(TiltSensor.normalize(null, BASE_NS, BASE_NS));
        assertNull(TiltSensor.normalize(new float[]{0.1f, 0.2f}, BASE_NS, BASE_NS));
        assertNull(TiltSensor.normalize(new float[]{Float.NaN, 0f, 0f}, BASE_NS, BASE_NS));
        assertNull(TiltSensor.normalize(new float[]{0f, Float.POSITIVE_INFINITY, 0f}, BASE_NS, BASE_NS));
        assertNull(TiltSensor.normalize(new float[]{0f, 0f, Float.NEGATIVE_INFINITY}, BASE_NS, BASE_NS));
        assertNull(TiltSensor.normalize(new float[]{0f, 0f, 0f}, BASE_NS - 1L, BASE_NS));

        TiltSensor.Sample sample = TiltSensor.normalize(
                new float[]{1.5f, -0.5f, 0.25f, 99f}, BASE_NS + 2_999L, BASE_NS);
        assertNotNull(sample);
        assertEquals(1.5, sample.xRadS, 1e-6);
        assertEquals(-0.5, sample.yRadS, 1e-6);
        assertEquals(0.25, sample.zRadS, 1e-6);
        assertEquals(2L, sample.elapsedSinceActivationUs);

        TiltSensor.Sample same = TiltSensor.normalize(
                new float[]{1.5f, -0.5f, 0.25f}, BASE_NS + 2_000L, BASE_NS);
        assertEquals(sample, same);
        assertEquals(sample.hashCode(), same.hashCode());
        assertTrue(sample.toString().contains("rad/s"));
        assertNotEquals(sample, "not-a-sample");
    }

    @Test
    public void activateAndStopEnforceStateMachineAndIdempotence() {
        ScriptedSource source = new ScriptedSource();
        TiltSensor sensor = new TiltSensor(source);

        source.available = false;
        assertEquals(TiltSensor.Activation.UNAVAILABLE, sensor.activate(BASE_NS));
        assertFalse(sensor.isActive());
        assertEquals(0, source.startCalls);

        source.available = true;
        source.accepts = false;
        assertEquals(TiltSensor.Activation.REFUSED, sensor.activate(BASE_NS));
        assertFalse(sensor.isActive());
        assertEquals(1, source.startCalls);

        source.accepts = true;
        assertEquals(TiltSensor.Activation.ACTIVE, sensor.activate(BASE_NS));
        assertTrue(sensor.isActive());
        assertEquals(2, source.startCalls);

        // Second activate while active is a no-op.
        assertEquals(TiltSensor.Activation.ACTIVE, sensor.activate(BASE_NS + 5_000L));
        assertEquals(2, source.startCalls);

        sensor.stop();
        assertFalse(sensor.isActive());
        assertEquals(1, source.stopCalls);

        // Second stop while inactive is a no-op.
        sensor.stop();
        assertEquals(1, source.stopCalls);
    }

    @Test
    public void deliverHandlesDuplicatesBackwardsClocksAndSelfRemovingListeners() {
        ScriptedSource source = new ScriptedSource();
        TiltSensor sensor = new TiltSensor(source);
        List<TiltSensor.Sample> received = new ArrayList<>();
        int[] discontinuities = new int[1];

        TiltSensor.Listener listener = new TiltSensor.Listener() {
            @Override
            public void onSample(TiltSensor.Sample sample) {
                received.add(sample);
            }

            @Override
            public void onDiscontinuity() {
                discontinuities[0]++;
            }
        };

        // Deduplicated registration.
        sensor.addListener(null);
        sensor.addListener(listener);
        sensor.addListener(listener);

        // Ignored while inactive.
        sensor.deliver(new float[]{1f, 0f, 0f}, BASE_NS + 1_000L);
        assertTrue(received.isEmpty());

        assertEquals(TiltSensor.Activation.ACTIVE, sensor.activate(BASE_NS));
        sensor.deliver(new float[]{1f, 0f, 0f}, BASE_NS + 10_000L);
        // Same microsecond timestamp ignored.
        sensor.deliver(new float[]{2f, 0f, 0f}, BASE_NS + 10_500L);
        assertEquals(1, received.size());

        // Clock step backward triggers discontinuity without delivering sample.
        sensor.deliver(new float[]{3f, 0f, 0f}, BASE_NS + 5_000L);
        assertEquals(1, received.size());
        assertEquals(1, discontinuities[0]);

        // Unusable reading triggers discontinuity.
        sensor.deliver(new float[]{Float.NaN, 0f, 0f}, BASE_NS + 20_000L);
        assertEquals(2, discontinuities[0]);

        // Stop emits discontinuity once.
        sensor.stop();
        assertEquals(3, discontinuities[0]);

        sensor.removeListener(listener);
        assertEquals(TiltSensor.Activation.ACTIVE, sensor.activate(BASE_NS + 50_000L));
        sensor.deliver(new float[]{1f, 0f, 0f}, BASE_NS + 60_000L);
        assertEquals(1, received.size());
    }
}
