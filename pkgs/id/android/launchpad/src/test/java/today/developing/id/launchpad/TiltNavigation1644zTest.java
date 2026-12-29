package today.developing.id.launchpad;

import org.junit.Test;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

/**
 * Pure-JVM JUnit 4 unit tests for {@link TiltNavigation} quarter-turn rotation mapping,
 * deadband/trigger arming, gap/rotation disarming, and web-shell parity (Refs #5199).
 */
public final class TiltNavigation1644zTest {

    @Test
    public void rotationNormalizationAndFocusDirectionMatchQuarterTurns() {
        assertTrue(TiltNavigation.isValidQuarterTurn(0));
        assertTrue(TiltNavigation.isValidQuarterTurn(90));
        assertTrue(TiltNavigation.isValidQuarterTurn(180));
        assertTrue(TiltNavigation.isValidQuarterTurn(270));
        assertFalse(TiltNavigation.isValidQuarterTurn(45));
        assertFalse(TiltNavigation.isValidQuarterTurn(360));

        assertEquals(0, TiltNavigation.normalizeDegrees(360));
        assertEquals(270, TiltNavigation.normalizeDegrees(-90));
        assertEquals(180, TiltNavigation.normalizeDegrees(-180));
        assertEquals(-1, TiltNavigation.normalizeDegrees(45));

        assertEquals(0, TiltNavigation.degreesForSurfaceRotation(0));
        assertEquals(90, TiltNavigation.degreesForSurfaceRotation(1));
        assertEquals(180, TiltNavigation.degreesForSurfaceRotation(2));
        assertEquals(270, TiltNavigation.degreesForSurfaceRotation(3));
        assertEquals(-1, TiltNavigation.degreesForSurfaceRotation(4));
        assertEquals(-1, TiltNavigation.degreesForSurfaceRotation(-1));

        assertEquals(0, TiltNavigation.surfaceRotationForDegrees(0));
        assertEquals(3, TiltNavigation.surfaceRotationForDegrees(270));
        assertEquals(-1, TiltNavigation.surfaceRotationForDegrees(120));

        assertEquals(TiltNavigation.FOCUS_FORWARD, TiltNavigation.focusDirection(TiltNavigation.Action.RIGHT));
        assertEquals(TiltNavigation.FOCUS_BACKWARD, TiltNavigation.focusDirection(TiltNavigation.Action.LEFT));

        TiltSensor.Sample sample = new TiltSensor.Sample(2.0, 3.0, 4.0, 1000L);
        assertEquals(Double.valueOf(3.0), TiltNavigation.screenVerticalRate(sample, 0));
        assertEquals(Double.valueOf(-2.0), TiltNavigation.screenVerticalRate(sample, 90));
        assertEquals(Double.valueOf(-3.0), TiltNavigation.screenVerticalRate(sample, 180));
        assertEquals(Double.valueOf(2.0), TiltNavigation.screenVerticalRate(sample, 270));
        assertNull(TiltNavigation.screenVerticalRate(sample, 45));
        assertNull(TiltNavigation.screenVerticalRate(null, 0));
    }

    @Test
    public void constructorRejectsInvalidThresholdsAndNullCollaborators() {
        TiltNavigation.Rotation rot = () -> 0;
        TiltNavigation.Navigator nav = action -> {};
        try {
            new TiltNavigation(0.3, 0.35, 200_000L, rot, nav);
            fail("Expected IllegalArgumentException when triggerRadS <= neutralRadS");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("Invalid"));
        }
        try {
            new TiltNavigation(1.5, 0.35, 0L, rot, nav);
            fail("Expected IllegalArgumentException when maxGapUs <= 0");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("Invalid"));
        }
        try {
            TiltNavigation.withDefaults(null, nav);
            fail("Expected IllegalArgumentException when rotation is null");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("rotation"));
        }
    }

    @Test
    public void gestureRequiresNeutralArmingAndDisarmsOnGapRotationOrDiscontinuity() {
        int[] rotDeg = new int[] {0};
        List<TiltNavigation.Action> actions = new ArrayList<TiltNavigation.Action>();
        TiltNavigation nav = TiltNavigation.withDefaults(() -> rotDeg[0], actions::add);

        assertFalse(nav.isArmed());
        assertEquals(-1, nav.lastRotationDegrees());
        assertEquals(-1, nav.lastAngleDegrees());
        assertEquals(-1L, nav.lastTimestampUs());
        assertTrue(nav.isWithinNeutral(0.35));
        assertFalse(nav.isWithinNeutral(Double.NaN));
        assertTrue(nav.meetsTrigger(-1.5));
        assertFalse(nav.meetsTrigger(Double.POSITIVE_INFINITY));

        // High rate without prior neutral sample does not fire.
        nav.onSample(new TiltSensor.Sample(0.0, 2.0, 0.0, 10_000L));
        assertTrue(actions.isEmpty());
        assertFalse(nav.isArmed());

        // Neutral reading arms detector; positive flick fires RIGHT and disarms.
        nav.onSample(new TiltSensor.Sample(0.0, 0.1, 0.0, 30_000L));
        assertTrue(nav.isArmed());
        nav.onSample(new TiltSensor.Sample(0.0, 1.8, 0.0, 50_000L));
        assertFalse(nav.isArmed());
        assertEquals(Arrays.asList(TiltNavigation.Action.RIGHT), actions);

        // Second flick without returning to neutral does not double-fire.
        nav.onSample(new TiltSensor.Sample(0.0, -2.0, 0.0, 70_000L));
        assertEquals(1, actions.size());

        // Re-arm via neutral, then exceed maxGapUs -> disarms so flick is ignored.
        nav.onSample(new TiltSensor.Sample(0.0, 0.0, 0.0, 90_000L));
        assertTrue(nav.isArmed());
        nav.onSample(new TiltSensor.Sample(0.0, -2.0, 0.0, 350_000L));
        assertEquals(1, actions.size());

        // Re-arm at rotation 90 (-xRadS is screen vertical rate), fire LEFT, then discontinuity resets.
        rotDeg[0] = 90;
        nav.onSample(new TiltSensor.Sample(0.0, 0.0, 0.0, 370_000L));
        assertTrue(nav.isArmed());
        nav.onSample(new TiltSensor.Sample(2.0, 0.0, 0.0, 390_000L));
        assertEquals(Arrays.asList(TiltNavigation.Action.RIGHT, TiltNavigation.Action.LEFT), actions);

        nav.onDiscontinuity();
        assertFalse(nav.isArmed());
        assertEquals(-1, nav.lastRotationDegrees());
        assertEquals(-1L, nav.lastTimestampUs());
    }
}
