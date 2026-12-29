package today.developing.id.launchpad;

import org.junit.Test;

import java.util.ArrayList;
import java.util.List;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

/**
 * Hardening unit tests for {@link TiltNavigation} (#21844) covering constructor guards, exact
 * quarter-turn screen-vertical basis projection, degree/surface-rotation helpers, arm/trigger/disarm
 * state transitions across all four display rotations, and {@link TiltSensor} discontinuity resets.
 */
public final class TiltNavigation0440zTest {
    private static TiltSensor.Sample sample(double x, double y, double z, long us) {
        return new TiltSensor.Sample(x, y, z, us);
    }

    @Test
    public void constructorValidatesThresholdsGapAndCallbacks() {
        TiltNavigation.Rotation rot = () -> 0;
        TiltNavigation.Navigator nav = action -> {};

        double[][] invalidThresholds = {
                {Double.NaN, 0.3, 1000},
                {Double.POSITIVE_INFINITY, 0.3, 1000},
                {1.5, Double.NaN, 1000},
                {1.5, -0.1, 1000},
                {0.35, 0.35, 1000},
                {0.2, 0.35, 1000},
                {1.5, 0.35, 0},
                {1.5, 0.35, -50}
        };
        for (double[] row : invalidThresholds) {
            try {
                new TiltNavigation(row[0], row[1], (long) row[2], rot, nav);
                fail("Expected IllegalArgumentException for thresholds");
            } catch (IllegalArgumentException expected) {
                // expected
            }
        }

        try {
            new TiltNavigation(1.5, 0.35, 200_000L, null, nav);
            fail("Expected IllegalArgumentException for null rotation");
        } catch (IllegalArgumentException expected) {
            // expected
        }
        try {
            new TiltNavigation(1.5, 0.35, 200_000L, rot, null);
            fail("Expected IllegalArgumentException for null navigator");
        } catch (IllegalArgumentException expected) {
            // expected
        }

        TiltNavigation defaults = TiltNavigation.withDefaults(rot, nav);
        assertEquals(TiltNavigation.DEFAULT_TRIGGER_RAD_S, defaults.triggerRadS(), 0.0);
        assertEquals(TiltNavigation.DEFAULT_NEUTRAL_RAD_S, defaults.neutralRadS(), 0.0);
        assertEquals(TiltNavigation.DEFAULT_MAX_GAP_US, defaults.maxGapUs());
        assertFalse(defaults.isArmed());
        assertEquals(-1, defaults.lastRotationDegrees());
        assertEquals(-1, defaults.lastAngleDegrees());
        assertEquals(-1L, defaults.lastTimestampUs());
    }

    @Test
    public void rotationHelpersBasisProjectionAndFocusDirectionMatchContract() {
        assertTrue(TiltNavigation.isValidQuarterTurn(0));
        assertTrue(TiltNavigation.isValidQuarterTurn(90));
        assertTrue(TiltNavigation.isValidQuarterTurn(180));
        assertTrue(TiltNavigation.isValidQuarterTurn(270));
        assertFalse(TiltNavigation.isValidQuarterTurn(45));
        assertFalse(TiltNavigation.isValidQuarterTurn(360));

        assertEquals(0, TiltNavigation.normalizeDegrees(360));
        assertEquals(90, TiltNavigation.normalizeDegrees(450));
        assertEquals(270, TiltNavigation.normalizeDegrees(-90));
        assertEquals(180, TiltNavigation.normalizeDegrees(-180));
        assertEquals(0, TiltNavigation.normalizeDegrees(-360));
        assertEquals(-1, TiltNavigation.normalizeDegrees(45));
        assertEquals(-1, TiltNavigation.normalizeDegrees(-45));

        for (int sr = 0; sr <= 3; sr++) {
            int deg = TiltNavigation.degreesForSurfaceRotation(sr);
            assertEquals(sr * 90, deg);
            assertEquals(sr, TiltNavigation.surfaceRotationForDegrees(deg));
        }
        assertEquals(-1, TiltNavigation.degreesForSurfaceRotation(-1));
        assertEquals(-1, TiltNavigation.degreesForSurfaceRotation(4));
        assertEquals(-1, TiltNavigation.surfaceRotationForDegrees(45));

        TiltSensor.Sample s = sample(2.5, -1.25, 9.0, 1_000L);
        assertEquals(-1.25, TiltNavigation.screenVerticalRate(s, 0), 0.0);
        assertEquals(-2.5, TiltNavigation.screenVerticalRate(s, 90), 0.0);
        assertEquals(1.25, TiltNavigation.screenVerticalRate(s, 180), 0.0);
        assertEquals(2.5, TiltNavigation.screenVerticalRate(s, 270), 0.0);
        assertNull(TiltNavigation.screenVerticalRate(s, 45));
        assertNull(TiltNavigation.screenVerticalRate(null, 0));

        assertEquals(TiltNavigation.FOCUS_FORWARD, TiltNavigation.focusDirection(TiltNavigation.Action.RIGHT));
        assertEquals(TiltNavigation.FOCUS_BACKWARD, TiltNavigation.focusDirection(TiltNavigation.Action.LEFT));
        try {
            TiltNavigation.focusDirection(null);
            fail("Expected IllegalArgumentException for null action");
        } catch (IllegalArgumentException expected) {
            // expected
        }
    }

    @Test
    public void armTriggerDisarmAndReArmAcrossAllFourQuarterTurns() {
        int[] rotations = {0, 90, 180, 270};
        for (int deg : rotations) {
            List<TiltNavigation.Action> fired = new ArrayList<TiltNavigation.Action>();
            final int currentDeg = deg;
            TiltNavigation nav = TiltNavigation.withDefaults(() -> currentDeg, fired::add);

            // Trigger before neutral must not fire.
            assertNull(nav.accept(sample(2.0, 2.0, 0.0, 10_000L), deg));
            assertFalse(nav.isArmed());

            // Neutral arms detector.
            assertNull(nav.accept(sample(0.1, 0.1, 0.0, 30_000L), deg));
            assertTrue(nav.isArmed());

            // Positive screen-vertical rate fires RIGHT and disarms.
            TiltSensor.Sample pos = deg == 0 ? sample(0.0, 1.6, 0.0, 50_000L)
                    : deg == 90 ? sample(-1.6, 0.0, 0.0, 50_000L)
                    : deg == 180 ? sample(0.0, -1.6, 0.0, 50_000L)
                    : sample(1.6, 0.0, 0.0, 50_000L);
            nav.onSample(pos);
            assertEquals(1, fired.size());
            assertEquals(TiltNavigation.Action.RIGHT, fired.get(0));
            assertFalse(nav.isArmed());

            // Continued high rate without neutral does not re-fire.
            TiltSensor.Sample posAgain = deg == 0 ? sample(0.0, 1.8, 0.0, 70_000L)
                    : deg == 90 ? sample(-1.8, 0.0, 0.0, 70_000L)
                    : deg == 180 ? sample(0.0, -1.8, 0.0, 70_000L)
                    : sample(1.8, 0.0, 0.0, 70_000L);
            nav.onSample(posAgain);
            assertEquals(1, fired.size());

            // Neutral re-arms; opposite flick fires LEFT.
            nav.onSample(sample(0.0, 0.0, 0.0, 90_000L));
            assertTrue(nav.isArmed());
            TiltSensor.Sample neg = deg == 0 ? sample(0.0, -1.5, 0.0, 110_000L)
                    : deg == 90 ? sample(1.5, 0.0, 0.0, 110_000L)
                    : deg == 180 ? sample(0.0, 1.5, 0.0, 110_000L)
                    : sample(-1.5, 0.0, 0.0, 110_000L);
            nav.onSample(neg);
            assertEquals(2, fired.size());
            assertEquals(TiltNavigation.Action.LEFT, fired.get(1));
        }
    }

    @Test
    public void gapRotationChangeNonMonotonicAndDiscontinuityDisarmOrReset() {
        TiltNavigation nav = new TiltNavigation(1.5, 0.35, 100_000L, () -> 0, action -> {});
        assertTrue(nav.isWithinNeutral(-0.35));
        assertFalse(nav.isWithinNeutral(Double.NaN));
        assertTrue(nav.meetsTrigger(-1.5));
        assertFalse(nav.meetsTrigger(Double.POSITIVE_INFINITY));

        // Exact maxGapUs preserves armed state.
        assertNull(nav.accept(sample(0.0, 0.0, 0.0, 10_000L), 0));
        assertEquals(TiltNavigation.Action.RIGHT, nav.accept(sample(0.0, 1.6, 0.0, 110_000L), 0));

        // Gap > maxGapUs disarms.
        assertNull(nav.accept(sample(0.0, 0.0, 0.0, 120_000L), 0));
        assertTrue(nav.isArmed());
        assertNull(nav.accept(sample(0.0, 2.0, 0.0, 220_001L), 0));
        assertFalse(nav.isArmed());

        // Rotation change disarms.
        assertNull(nav.accept(sample(0.0, 0.0, 0.0, 240_000L), 0));
        assertTrue(nav.isArmed());
        assertNull(nav.accept(sample(-2.0, 0.0, 0.0, 260_000L), 90));
        assertFalse(nav.isArmed());
        assertEquals(90, nav.lastRotationDegrees());

        // Clock step-back and NaN rate reset state completely.
        assertNull(nav.accept(sample(0.0, 0.0, 0.0, 260_000L), 90));
        assertEquals(-1L, nav.lastTimestampUs());
        assertEquals(-1, nav.lastAngleDegrees());

        assertNull(nav.accept(sample(0.0, 0.0, 0.0, 300_000L), 0));
        assertTrue(nav.isArmed());
        nav.onDiscontinuity();
        assertFalse(nav.isArmed());
        assertEquals(-1L, nav.lastTimestampUs());
    }
}
