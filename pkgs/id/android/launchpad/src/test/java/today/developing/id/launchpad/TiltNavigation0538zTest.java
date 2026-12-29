package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import org.junit.Test;

/**
 * Pure-JVM JUnit 4 tests for {@link TiltNavigation} display-rotation projection,
 * arming/re-arming state machine, gap/discontinuity resets, and threshold guards
 * (Refs #21844, Refs #5199).
 */
public final class TiltNavigation0538zTest {

    private static TiltSensor.Sample sample(double x, double y, long us) {
        return new TiltSensor.Sample(x, y, 0.0, us);
    }

    @Test
    public void quarterTurnRotationAndSurfaceHelpersRoundTrip() {
        for (int rot = 0; rot <= 3; rot++) {
            int deg = TiltNavigation.degreesForSurfaceRotation(rot);
            assertEquals(rot * 90, deg);
            assertTrue(TiltNavigation.isValidQuarterTurn(deg));
            assertEquals(rot, TiltNavigation.surfaceRotationForDegrees(deg));
        }
        assertEquals(-1, TiltNavigation.degreesForSurfaceRotation(-1));
        assertEquals(-1, TiltNavigation.degreesForSurfaceRotation(4));
        assertEquals(-1, TiltNavigation.surfaceRotationForDegrees(45));
        assertEquals(270, TiltNavigation.normalizeDegrees(-90));
        assertEquals(90, TiltNavigation.normalizeDegrees(450));
        assertEquals(-1, TiltNavigation.normalizeDegrees(45));

        assertEquals(TiltNavigation.FOCUS_FORWARD, TiltNavigation.focusDirection(TiltNavigation.Action.RIGHT));
        assertEquals(TiltNavigation.FOCUS_BACKWARD, TiltNavigation.focusDirection(TiltNavigation.Action.LEFT));
    }

    @Test
    public void screenVerticalRateProjectsAcrossAllFourQuarterTurns() {
        TiltSensor.Sample s = sample(1.25, 2.5, 10_000L);
        assertEquals(Double.valueOf(2.5), TiltNavigation.screenVerticalRate(s, 0));
        assertEquals(Double.valueOf(-1.25), TiltNavigation.screenVerticalRate(s, 90));
        assertEquals(Double.valueOf(-2.5), TiltNavigation.screenVerticalRate(s, 180));
        assertEquals(Double.valueOf(1.25), TiltNavigation.screenVerticalRate(s, 270));
        assertNull(TiltNavigation.screenVerticalRate(s, 45));
        assertNull(TiltNavigation.screenVerticalRate(null, 0));
    }

    @Test
    public void armTriggerDisarmAndRearmSequenceFiresExpectedLeftAndRightActions() {
        final List<TiltNavigation.Action> actions = new ArrayList<TiltNavigation.Action>();
        TiltNavigation nav = TiltNavigation.withDefaults(
                new TiltNavigation.Rotation() {
                    @Override public int degrees() { return 0; }
                },
                new TiltNavigation.Navigator() {
                    @Override public void navigate(TiltNavigation.Action action) { actions.add(action); }
                });

        assertFalse(nav.isArmed());
        assertTrue(nav.isWithinNeutral(0.35));
        assertFalse(nav.isWithinNeutral(0.36));
        assertTrue(nav.meetsTrigger(-1.5));
        assertFalse(nav.meetsTrigger(1.49));

        // Flick before neutral does not fire.
        nav.onSample(sample(0.0, 2.0, 10_000L));
        assertTrue(actions.isEmpty());
        assertFalse(nav.isArmed());

        // Neutral reading arms detector; positive flick fires RIGHT and disarms.
        nav.onSample(sample(0.0, 0.1, 30_000L));
        assertTrue(nav.isArmed());
        nav.onSample(sample(0.0, 1.8, 50_000L));
        assertEquals(Arrays.asList(TiltNavigation.Action.RIGHT), actions);
        assertFalse(nav.isArmed());

        // Continued high rate stays disarmed until another neutral reading arrives.
        nav.onSample(sample(0.0, 2.1, 70_000L));
        assertEquals(1, actions.size());

        // Re-arm and flick left.
        nav.onSample(sample(0.0, 0.0, 90_000L));
        assertTrue(nav.isArmed());
        nav.onSample(sample(0.0, -1.7, 110_000L));
        assertEquals(Arrays.asList(TiltNavigation.Action.RIGHT, TiltNavigation.Action.LEFT), actions);
    }

    @Test
    public void gapRotationChangeBackwardClockAndDiscontinuityDisarmDetector() {
        final int[] currentDeg = new int[] { 0 };
        final List<TiltNavigation.Action> actions = new ArrayList<TiltNavigation.Action>();
        TiltNavigation nav = TiltNavigation.withDefaults(
                new TiltNavigation.Rotation() {
                    @Override public int degrees() { return currentDeg[0]; }
                },
                new TiltNavigation.Navigator() {
                    @Override public void navigate(TiltNavigation.Action action) { actions.add(action); }
                });

        // Arm at t=10ms, then exceed maxGapUs (200ms) -> disarms so flick does not fire.
        nav.onSample(sample(0.0, 0.0, 10_000L));
        assertTrue(nav.isArmed());
        nav.onSample(sample(0.0, 2.0, 250_000L));
        assertTrue(actions.isEmpty());
        assertFalse(nav.isArmed());

        // Arm at rotation 0, rotate to 90 -> disarms.
        nav.onSample(sample(0.0, 0.0, 270_000L));
        assertTrue(nav.isArmed());
        currentDeg[0] = 90;
        nav.onSample(sample(-2.0, 0.0, 290_000L));
        assertTrue(actions.isEmpty());
        assertEquals(90, nav.lastRotationDegrees());

        // Discontinuity resets timestamp and rotation tracking.
        nav.onDiscontinuity();
        assertFalse(nav.isArmed());
        assertEquals(-1, nav.lastAngleDegrees());
        assertEquals(-1L, nav.lastTimestampUs());
    }

    @Test(expected = IllegalArgumentException.class)
    public void constructorRejectsNonPositiveGapOrInvertedThresholds() {
        new TiltNavigation(
                0.3,
                0.5,
                200_000L,
                new TiltNavigation.Rotation() {
                    @Override public int degrees() { return 0; }
                },
                new TiltNavigation.Navigator() {
                    @Override public void navigate(TiltNavigation.Action action) {}
                });
    }
}
