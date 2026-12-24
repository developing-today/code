package today.developing.id.launchpad;

import org.junit.Test;

import java.util.ArrayList;
import java.util.List;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/**
 * JVM oracle tests for {@link TiltSensor} (#21844). The oracle is the shared
 * sample contract in {@code id_worlds::world_session::tilt}: right-handed
 * device-local axes in radians per second, timestamped in microseconds since
 * explicit activation, with Android's gyroscope frame passed through unchanged.
 */
public class TiltSensorTest {
    static final long ACTIVATED_NS = 5_000_000_000L;

    /** A scripted platform sensor. */
    static final class FakeSource implements TiltSensor.Source {
        boolean available = true;
        boolean accepts = true;
        int starts;
        int stops;
        TiltSensor sink;

        @Override public boolean available() { return available; }

        @Override public boolean start(TiltSensor sink) {
            starts++;
            if (!accepts) return false;
            this.sink = sink;
            return true;
        }

        @Override public void stop() {
            stops++;
            sink = null;
        }

        void reading(float x, float y, float z, long eventNs) {
            if (sink != null) sink.deliver(new float[] {x, y, z}, eventNs);
        }
    }

    /** Records what a listener heard, in order. */
    static final class Recorder implements TiltSensor.Listener {
        final List<String> heard = new ArrayList<String>();
        final List<TiltSensor.Sample> samples = new ArrayList<TiltSensor.Sample>();

        @Override public void onSample(TiltSensor.Sample sample) {
            samples.add(sample);
            heard.add("sample@" + sample.elapsedSinceActivationUs);
        }

        @Override public void onDiscontinuity() {
            heard.add("break");
        }
    }

    @Test public void normalizeKeepsDeviceAxesAndCountsMicrosecondsFromActivation() {
        TiltSensor.Sample sample = TiltSensor.normalize(
                new float[] {0.25f, -0.5f, 1.0f}, ACTIVATED_NS + 42_000_000L, ACTIVATED_NS);
        assertEquals(new TiltSensor.Sample(0.25, -0.5, 1.0, 42_000L), sample);
    }

    @Test public void normalizeRefusesReadingsThatCannotBeSamples() {
        assertNull(TiltSensor.normalize(null, ACTIVATED_NS, ACTIVATED_NS));
        assertNull(TiltSensor.normalize(new float[] {1f, 2f}, ACTIVATED_NS, ACTIVATED_NS));
        float[] bad = {Float.NaN, Float.POSITIVE_INFINITY, Float.NEGATIVE_INFINITY};
        for (float value : bad) {
            for (int axis = 0; axis < 3; axis++) {
                float[] values = {0f, 0f, 0f};
                values[axis] = value;
                assertNull(TiltSensor.normalize(values, ACTIVATED_NS, ACTIVATED_NS));
            }
        }
        // A reading stamped before the opt-in belongs to no session.
        assertNull(TiltSensor.normalize(new float[] {0f, 0f, 0f}, ACTIVATED_NS - 1, ACTIVATED_NS));
        // Extra axes (some devices append uncalibrated values) are ignored.
        assertEquals(new TiltSensor.Sample(1, 2, 3, 0),
                TiltSensor.normalize(new float[] {1f, 2f, 3f, 9f}, ACTIVATED_NS, ACTIVATED_NS));
    }

    @Test public void nothingIsReadBeforeTheExplicitActivation() {
        FakeSource source = new FakeSource();
        TiltSensor sensor = new TiltSensor(source);
        Recorder recorder = new Recorder();
        sensor.addListener(recorder);
        sensor.deliver(new float[] {1f, 1f, 1f}, ACTIVATED_NS);
        assertEquals(0, source.starts);
        assertTrue(recorder.heard.isEmpty());
        assertFalse(sensor.isActive());
    }

    @Test public void aMissingOrRefusedSensorIsReportedAndStaysInactive() {
        FakeSource missing = new FakeSource();
        missing.available = false;
        TiltSensor none = new TiltSensor(missing);
        assertEquals(TiltSensor.Activation.UNAVAILABLE, none.activate(ACTIVATED_NS));
        assertEquals(0, missing.starts);
        assertFalse(none.isActive());

        FakeSource refusing = new FakeSource();
        refusing.accepts = false;
        TiltSensor refused = new TiltSensor(refusing);
        Recorder recorder = new Recorder();
        refused.addListener(recorder);
        assertEquals(TiltSensor.Activation.REFUSED, refused.activate(ACTIVATED_NS));
        assertFalse(refused.isActive());
        refused.deliver(new float[] {1f, 1f, 1f}, ACTIVATED_NS + 1_000);
        assertTrue(recorder.heard.isEmpty());
        // A refused start leaves nothing to stop.
        refused.stop();
        assertEquals(0, refusing.stops);
    }

    @Test public void stoppingEndsTheSessionAndAResumeStartsANewClock() {
        FakeSource source = new FakeSource();
        TiltSensor sensor = new TiltSensor(source);
        Recorder recorder = new Recorder();
        sensor.addListener(recorder);
        sensor.addListener(recorder);

        assertEquals(TiltSensor.Activation.ACTIVE, sensor.activate(ACTIVATED_NS));
        assertEquals(TiltSensor.Activation.ACTIVE, sensor.activate(ACTIVATED_NS + 999));
        assertEquals("a second activate does not register twice", 1, source.starts);
        source.reading(0f, 0.1f, 0f, ACTIVATED_NS + 20_000_000L);

        sensor.stop(); // onPause
        sensor.stop();
        assertEquals(1, source.stops);
        assertFalse(sensor.isActive());

        long resumed = ACTIVATED_NS + 60_000_000_000L;
        assertEquals(TiltSensor.Activation.ACTIVE, sensor.activate(resumed));
        source.reading(0f, 0.1f, 0f, resumed + 5_000_000L);
        // One listener registration; the stop is one break; the clock restarts.
        assertEquals(java.util.Arrays.asList("sample@20000", "break", "sample@5000"), recorder.heard);
    }

    @Test public void anUnusableReadingOrAClockStepBackBreaksTheRun() {
        FakeSource source = new FakeSource();
        TiltSensor sensor = new TiltSensor(source);
        Recorder recorder = new Recorder();
        sensor.addListener(recorder);
        sensor.activate(ACTIVATED_NS);

        source.reading(0f, 0f, 0f, ACTIVATED_NS + 10_000_000L);
        source.reading(0f, 0f, 0f, ACTIVATED_NS + 10_000_000L); // same instant: dropped
        source.reading(Float.NaN, 0f, 0f, ACTIVATED_NS + 20_000_000L);
        source.reading(0f, 0f, 0f, ACTIVATED_NS + 30_000_000L);
        source.reading(0f, 0f, 0f, ACTIVATED_NS + 25_000_000L); // stepped back
        source.reading(0f, 0f, 0f, ACTIVATED_NS + 26_000_000L);
        assertEquals(java.util.Arrays.asList(
                "sample@10000", "break", "sample@30000", "break", "sample@26000"), recorder.heard);

        sensor.removeListener(recorder);
        source.reading(0f, 0f, 0f, ACTIVATED_NS + 40_000_000L);
        assertEquals(5, recorder.heard.size());
    }
}
