package today.developing.id.launchpad;

import org.junit.Test;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.fail;

/**
 * JVM oracle tests for {@link TiltNavigation} (#21844), replaying rotated-screen
 * gyroscope traces through {@link TiltSensor}. The oracle is the web mapper's
 * rule set ({@code web/src/input/tilt-navigation.ts}): the rate about the
 * screen's vertical axis, a neutral reading before each step, one step per
 * gesture, and a disarm on a gap, a rotation change or a broken run.
 */
public class TiltNavigationTest {
    private static final double TRIGGER = 1.0;
    private static final double NEUTRAL = 0.2;
    private static final long MAX_GAP_US = 100_000L;
    private static final long START_NS = 1_000_000_000L;
    private static final long STEP_NS = 20_000_000L; // 50 Hz, SENSOR_DELAY_GAME

    /** A device-local reading whose screen-vertical rate is {@code rate} at {@code angle}. */
    private static float[] screenVertical(double rate, int angle) {
        switch (angle) {
            case 0: return new float[] {0f, (float) rate, 0f};
            case 90: return new float[] {(float) -rate, 0f, 0f};
            case 180: return new float[] {0f, (float) -rate, 0f};
            case 270: return new float[] {(float) rate, 0f, 0f};
            default: throw new IllegalArgumentException("angle");
        }
    }

    private static final class Rig {
        final TiltSensorTest.FakeSource source = new TiltSensorTest.FakeSource();
        final TiltSensor sensor = new TiltSensor(source);
        final List<TiltNavigation.Action> actions = new ArrayList<TiltNavigation.Action>();
        int angle;
        long now = START_NS;

        Rig(int angle) {
            this.angle = angle;
            TiltNavigation navigation = new TiltNavigation(TRIGGER, NEUTRAL, MAX_GAP_US,
                    () -> this.angle, actions::add);
            sensor.addListener(navigation);
            sensor.activate(START_NS);
        }

        /** Replay screen-vertical rates, one per sensor tick, in the current rotation. */
        Rig play(double... rates) {
            for (double rate : rates) {
                now += STEP_NS;
                float[] values = screenVertical(rate, angle);
                source.reading(values[0], values[1], values[2], now);
            }
            return this;
        }
    }

    @Test public void theSameGestureStepsTheSameWayInEveryScreenRotation() {
        for (int angle : new int[] {0, 90, 180, 270}) {
            Rig rig = new Rig(angle).play(0.0, 1.4, 0.6, 0.0, -1.3, 0.1);
            assertEquals("rotation " + angle,
                    Arrays.asList(TiltNavigation.Action.RIGHT, TiltNavigation.Action.LEFT), rig.actions);
        }
    }

    @Test public void aGestureNeedsANeutralStartAndStepsOnce() {
        // Already moving when the session starts: no step until it settles.
        Rig rig = new Rig(0).play(1.5, 1.6, 1.5);
        assertEquals(0, rig.actions.size());
        // Settled, then one sustained swing: one step, not one per reading.
        rig.play(0.1, 1.2, 1.5, 1.8, 1.1);
        assertEquals(Arrays.asList(TiltNavigation.Action.RIGHT), rig.actions);
        // Below the trigger after a neutral reading: nothing.
        rig.play(0.0, 0.9, 0.5);
        assertEquals(1, rig.actions.size());
    }

    @Test public void aGapARotationChangeOrAStopDisarmsTheGesture() {
        Rig gap = new Rig(0).play(0.0);
        gap.now += 5 * STEP_NS; // 120 ms without a reading
        gap.play(1.5);
        assertEquals(0, gap.actions.size());

        Rig turned = new Rig(0).play(0.0);
        turned.angle = 90;
        turned.play(1.5);
        assertEquals(0, turned.actions.size());

        Rig paused = new Rig(0).play(0.0);
        paused.sensor.stop();
        paused.sensor.activate(paused.now);
        paused.play(1.5);
        assertEquals(0, paused.actions.size());
        paused.play(0.0, 1.5);
        assertEquals(Arrays.asList(TiltNavigation.Action.RIGHT), paused.actions);
    }

    @Test public void onlyQuarterTurnsHaveAScreenVerticalAxis() {
        TiltSensor.Sample sample = new TiltSensor.Sample(1, 2, 3, 0);
        assertEquals(2.0, TiltNavigation.screenVerticalRate(sample, 0), 0);
        assertEquals(-1.0, TiltNavigation.screenVerticalRate(sample, 90), 0);
        assertEquals(-2.0, TiltNavigation.screenVerticalRate(sample, 180), 0);
        assertEquals(1.0, TiltNavigation.screenVerticalRate(sample, 270), 0);
        assertNull(TiltNavigation.screenVerticalRate(sample, 45));
    }

    @Test public void launchpadDefaultsStepOnAFlickButNotWhileReading() {
        TiltSensorTest.FakeSource source = new TiltSensorTest.FakeSource();
        TiltSensor sensor = new TiltSensor(source);
        List<TiltNavigation.Action> actions = new ArrayList<TiltNavigation.Action>();
        sensor.addListener(new TiltNavigation(TiltNavigation.DEFAULT_TRIGGER_RAD_S,
                TiltNavigation.DEFAULT_NEUTRAL_RAD_S, TiltNavigation.DEFAULT_MAX_GAP_US,
                () -> 0, actions::add));
        sensor.activate(START_NS);
        long now = START_NS;
        // Hand tremor while reading, then one flick each way at 50 Hz.
        double[] trace = {0.05, -0.2, 0.3, -0.1, 0.2, 2.1, 1.2, 0.1, -0.25, -2.4, -0.8, 0.0};
        for (double rate : trace) {
            now += STEP_NS;
            source.reading(0f, (float) rate, 0f, now);
        }
        assertEquals(Arrays.asList(TiltNavigation.Action.RIGHT, TiltNavigation.Action.LEFT), actions);
    }

    @Test public void stepsMoveFocusLikeTabAndSurfaceRotationsAreQuarterTurns() {
        // Oracle: android.view.View.FOCUS_FORWARD = 2, FOCUS_BACKWARD = 1
        // (android-35 android.jar); Surface.ROTATION_0..270 = 0..3.
        assertEquals(2, TiltNavigation.focusDirection(TiltNavigation.Action.RIGHT));
        assertEquals(1, TiltNavigation.focusDirection(TiltNavigation.Action.LEFT));
        assertEquals(0, TiltNavigation.degreesForSurfaceRotation(0));
        assertEquals(90, TiltNavigation.degreesForSurfaceRotation(1));
        assertEquals(180, TiltNavigation.degreesForSurfaceRotation(2));
        assertEquals(270, TiltNavigation.degreesForSurfaceRotation(3));
        assertEquals(-1, TiltNavigation.degreesForSurfaceRotation(4));
        assertNull(TiltNavigation.screenVerticalRate(new TiltSensor.Sample(1, 1, 1, 0),
                TiltNavigation.degreesForSurfaceRotation(-1)));
    }

    @Test public void thresholdsMustLeaveRoomBetweenNeutralAndTrigger() {
        double[][] bad = {
            {0.5, 0.5}, {0.2, 0.5}, {1.0, -0.1}, {Double.NaN, 0.1}, {Double.POSITIVE_INFINITY, 0.1},
        };
        for (double[] pair : bad) {
            try {
                new TiltNavigation(pair[0], pair[1], MAX_GAP_US, () -> 0, action -> {});
                fail("accepted trigger " + pair[0] + " neutral " + pair[1]);
            } catch (IllegalArgumentException expected) {
                // Oracle: the same thresholds the web mapper refuses.
            }
        }
        try {
            new TiltNavigation(TRIGGER, NEUTRAL, 0, () -> 0, action -> {});
            fail("accepted a zero sample gap");
        } catch (IllegalArgumentException expected) {
            // A gap must be positive.
        }
    }
}
