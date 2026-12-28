package today.developing.id.launchpad;

import org.junit.Test;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/** Pure-JVM JUnit 4 tests for {@link TiltNavigation} gesture arming and rotation mapping. */
public final class TiltNavigation1341zTest {

    @Test
    public void quarterTurnRotationAndScreenVerticalRateMapAllOrientations() {
        TiltSensor.Sample sample = new TiltSensor.Sample(1.2, 2.5, 0.4, 10_000L);
        assertEquals(2.5, TiltNavigation.screenVerticalRate(sample, 0), 1e-9);
        assertEquals(-1.2, TiltNavigation.screenVerticalRate(sample, 90), 1e-9);
        assertEquals(-2.5, TiltNavigation.screenVerticalRate(sample, 180), 1e-9);
        assertEquals(1.2, TiltNavigation.screenVerticalRate(sample, 270), 1e-9);
        assertNull(TiltNavigation.screenVerticalRate(sample, 45));
        assertNull(TiltNavigation.screenVerticalRate(null, 0));

        assertEquals(0, TiltNavigation.degreesForSurfaceRotation(0));
        assertEquals(90, TiltNavigation.degreesForSurfaceRotation(1));
        assertEquals(180, TiltNavigation.degreesForSurfaceRotation(2));
        assertEquals(270, TiltNavigation.degreesForSurfaceRotation(3));
        assertEquals(-1, TiltNavigation.degreesForSurfaceRotation(4));

        assertEquals(270, TiltNavigation.normalizeDegrees(-90));
        assertEquals(90, TiltNavigation.normalizeDegrees(450));
        assertEquals(-1, TiltNavigation.normalizeDegrees(45));

        assertEquals(2, TiltNavigation.surfaceRotationForDegrees(180));
        assertEquals(-1, TiltNavigation.surfaceRotationForDegrees(15));
        assertEquals(TiltNavigation.FOCUS_FORWARD, TiltNavigation.focusDirection(TiltNavigation.Action.RIGHT));
        assertEquals(TiltNavigation.FOCUS_BACKWARD, TiltNavigation.focusDirection(TiltNavigation.Action.LEFT));
    }

    @Test
    public void gestureRequiresNeutralArmingAndDisarmsOnGapRotationOrDiscontinuity() {
        final List<TiltNavigation.Action> actions = new ArrayList<TiltNavigation.Action>();
        final int[] angle = new int[]{0};
        TiltNavigation nav = TiltNavigation.withDefaults(
                new TiltNavigation.Rotation() {
                    @Override public int degrees() { return angle[0]; }
                },
                new TiltNavigation.Navigator() {
                    @Override public void navigate(TiltNavigation.Action action) { actions.add(action); }
                });

        // Initial high-rate sample without prior neutral does not fire.
        nav.onSample(new TiltSensor.Sample(0.0, 2.0, 0.0, 10_000L));
        assertFalse(nav.isArmed());
        assertTrue(actions.isEmpty());

        // Neutral reading arms the detector.
        nav.onSample(new TiltSensor.Sample(0.0, 0.1, 0.0, 30_000L));
        assertTrue(nav.isArmed());

        // Positive flick triggers RIGHT and disarms until another neutral reading.
        nav.onSample(new TiltSensor.Sample(0.0, 1.8, 0.0, 50_000L));
        assertFalse(nav.isArmed());
        assertEquals(Arrays.asList(TiltNavigation.Action.RIGHT), actions);

        // Sustained high rate does not double-fire.
        nav.onSample(new TiltSensor.Sample(0.0, 2.2, 0.0, 70_000L));
        assertEquals(1, actions.size());

        // Re-arm with neutral, then exceed maxGapUs (200_000us) -> disarms instead of firing.
        nav.onSample(new TiltSensor.Sample(0.0, 0.0, 0.0, 90_000L));
        assertTrue(nav.isArmed());
        nav.onSample(new TiltSensor.Sample(0.0, -2.0, 0.0, 350_000L));
        assertEquals(1, actions.size());
        assertFalse(nav.isArmed());

        // Re-arm, then rotate to 90 deg -> rotation change disarms instead of firing.
        nav.onSample(new TiltSensor.Sample(0.0, 0.0, 0.0, 370_000L));
        assertTrue(nav.isArmed());
        angle[0] = 90;
        nav.onSample(new TiltSensor.Sample(-2.0, 0.0, 0.0, 390_000L));
        assertEquals(1, actions.size());

        // Neutral at 90 deg arms; positive xRadS -> negative vertical rate -> LEFT.
        nav.onSample(new TiltSensor.Sample(0.0, 0.0, 0.0, 410_000L));
        nav.onSample(new TiltSensor.Sample(2.0, 0.0, 0.0, 430_000L));
        assertEquals(Arrays.asList(TiltNavigation.Action.RIGHT, TiltNavigation.Action.LEFT), actions);

        // Discontinuity resets state cleanly.
        nav.onDiscontinuity();
        assertEquals(-1, nav.lastAngleDegrees());
        assertEquals(-1L, nav.lastTimestampUs());
        assertFalse(nav.isArmed());
        assertTrue(nav.isWithinNeutral(0.35));
        assertTrue(nav.meetsTrigger(-1.5));
        assertFalse(nav.meetsTrigger(Double.NaN));
    }
}
