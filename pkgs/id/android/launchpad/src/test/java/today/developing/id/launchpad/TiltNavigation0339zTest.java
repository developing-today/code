package today.developing.id.launchpad;

import org.junit.Test;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

import static org.junit.Assert.*;

/**
 * Pure JVM regression tests for {@link TiltNavigation} (#21844) quarter-turn axis
 * projection, hysteresis arming, and discontinuity/gap resets.
 */
public final class TiltNavigation0339zTest {

    @Test
    public void rotationHelpersFocusDirectionAndConstructorGuards() {
        assertTrue(TiltNavigation.isValidQuarterTurn(0));
        assertTrue(TiltNavigation.isValidQuarterTurn(90));
        assertTrue(TiltNavigation.isValidQuarterTurn(180));
        assertTrue(TiltNavigation.isValidQuarterTurn(270));
        assertFalse(TiltNavigation.isValidQuarterTurn(45));
        assertFalse(TiltNavigation.isValidQuarterTurn(360));

        assertEquals(270, TiltNavigation.normalizeDegrees(-90));
        assertEquals(90, TiltNavigation.normalizeDegrees(450));
        assertEquals(-1, TiltNavigation.normalizeDegrees(30));

        for (int surface = 0; surface <= 3; surface++) {
            int deg = TiltNavigation.degreesForSurfaceRotation(surface);
            assertEquals(surface * 90, deg);
            assertEquals(surface, TiltNavigation.surfaceRotationForDegrees(deg));
        }
        assertEquals(-1, TiltNavigation.degreesForSurfaceRotation(4));
        assertEquals(-1, TiltNavigation.surfaceRotationForDegrees(45));

        assertEquals(TiltNavigation.FOCUS_FORWARD, TiltNavigation.focusDirection(TiltNavigation.Action.RIGHT));
        assertEquals(TiltNavigation.FOCUS_BACKWARD, TiltNavigation.focusDirection(TiltNavigation.Action.LEFT));

        TiltSensor.Sample s = new TiltSensor.Sample(2.0, 3.0, 4.0, 10_000L);
        assertEquals(3.0, TiltNavigation.screenVerticalRate(s, 0), 1e-9);
        assertEquals(-2.0, TiltNavigation.screenVerticalRate(s, 90), 1e-9);
        assertEquals(-3.0, TiltNavigation.screenVerticalRate(s, 180), 1e-9);
        assertEquals(2.0, TiltNavigation.screenVerticalRate(s, 270), 1e-9);
        assertNull(TiltNavigation.screenVerticalRate(s, 45));
        assertNull(TiltNavigation.screenVerticalRate(null, 0));

        try {
            new TiltNavigation(0.3, 0.5, 100_000L, () -> 0, action -> {});
            fail("Expected IllegalArgumentException when trigger <= neutral");
        } catch (IllegalArgumentException expected) {
            assertNotNull(expected.getMessage());
        }
    }

    @Test
    public void armingTriggerHysteresisAndDisarmingOnGapRotationAndDiscontinuity() {
        final int[] currentRot = { 0 };
        final List<TiltNavigation.Action> actions = new ArrayList<TiltNavigation.Action>();
        TiltNavigation nav = TiltNavigation.withDefaults(() -> currentRot[0], actions::add);

        assertFalse(nav.isArmed());
        assertEquals(-1, nav.lastAngleDegrees());
        assertEquals(-1L, nav.lastTimestampUs());
        assertTrue(nav.isWithinNeutral(0.35));
        assertFalse(nav.isWithinNeutral(Double.NaN));
        assertTrue(nav.meetsTrigger(-1.5));
        assertFalse(nav.meetsTrigger(Double.POSITIVE_INFINITY));

        // High rate before neutral arming must NOT fire.
        nav.onSample(new TiltSensor.Sample(0.0, 2.0, 0.0, 10_000L));
        assertTrue(actions.isEmpty());
        assertFalse(nav.isArmed());

        // Neutral reading arms, then positive y fires RIGHT and disarms.
        nav.onSample(new TiltSensor.Sample(0.0, 0.1, 0.0, 30_000L));
        assertTrue(nav.isArmed());
        nav.onSample(new TiltSensor.Sample(0.0, 1.8, 0.0, 50_000L));
        assertEquals(Arrays.asList(TiltNavigation.Action.RIGHT), actions);
        assertFalse(nav.isArmed());

        // Repeated high rate without returning to neutral must NOT double-fire.
        nav.onSample(new TiltSensor.Sample(0.0, 2.1, 0.0, 70_000L));
        assertEquals(1, actions.size());

        // Re-arm and fire LEFT on negative y.
        nav.onSample(new TiltSensor.Sample(0.0, 0.0, 0.0, 90_000L));
        nav.onSample(new TiltSensor.Sample(0.0, -1.7, 0.0, 110_000L));
        assertEquals(Arrays.asList(TiltNavigation.Action.RIGHT, TiltNavigation.Action.LEFT), actions);

        // Re-arm, then stall past DEFAULT_MAX_GAP_US (200_000 us): must disarm and not fire.
        nav.onSample(new TiltSensor.Sample(0.0, 0.0, 0.0, 130_000L));
        assertTrue(nav.isArmed());
        nav.onSample(new TiltSensor.Sample(0.0, 2.0, 0.0, 400_000L));
        assertEquals(2, actions.size());
        assertFalse(nav.isArmed());

        // Re-arm, then change display rotation: must disarm and not fire.
        nav.onSample(new TiltSensor.Sample(0.0, 0.0, 0.0, 420_000L));
        assertTrue(nav.isArmed());
        currentRot[0] = 90;
        nav.onSample(new TiltSensor.Sample(-2.0, 0.0, 0.0, 440_000L));
        assertEquals(2, actions.size());
        assertEquals(90, nav.lastRotationDegrees());

        // Discontinuity resets state completely.
        nav.onDiscontinuity();
        assertFalse(nav.isArmed());
        assertEquals(-1, nav.lastAngleDegrees());
        assertEquals(-1L, nav.lastTimestampUs());
    }
}
