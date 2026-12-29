package today.developing.id.launchpad;

import org.junit.Test;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;
import java.util.concurrent.atomic.AtomicInteger;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

public final class TiltNavigation1645zTest {

    @Test
    public void rotationNormalizationSurfaceMappingAndFocusDirectionsMatchSpec() {
        assertTrue(TiltNavigation.isValidQuarterTurn(0));
        assertTrue(TiltNavigation.isValidQuarterTurn(90));
        assertTrue(TiltNavigation.isValidQuarterTurn(180));
        assertTrue(TiltNavigation.isValidQuarterTurn(270));
        assertFalse(TiltNavigation.isValidQuarterTurn(45));
        assertFalse(TiltNavigation.isValidQuarterTurn(360));

        assertEquals(0, TiltNavigation.degreesForSurfaceRotation(0));
        assertEquals(90, TiltNavigation.degreesForSurfaceRotation(1));
        assertEquals(180, TiltNavigation.degreesForSurfaceRotation(2));
        assertEquals(270, TiltNavigation.degreesForSurfaceRotation(3));
        assertEquals(-1, TiltNavigation.degreesForSurfaceRotation(-1));
        assertEquals(-1, TiltNavigation.degreesForSurfaceRotation(4));

        assertEquals(0, TiltNavigation.surfaceRotationForDegrees(0));
        assertEquals(3, TiltNavigation.surfaceRotationForDegrees(270));
        assertEquals(-1, TiltNavigation.surfaceRotationForDegrees(45));

        assertEquals(270, TiltNavigation.normalizeDegrees(-90));
        assertEquals(90, TiltNavigation.normalizeDegrees(450));
        assertEquals(0, TiltNavigation.normalizeDegrees(360));
        assertEquals(-1, TiltNavigation.normalizeDegrees(30));

        assertEquals(TiltNavigation.FOCUS_FORWARD, TiltNavigation.focusDirection(TiltNavigation.Action.RIGHT));
        assertEquals(TiltNavigation.FOCUS_BACKWARD, TiltNavigation.focusDirection(TiltNavigation.Action.LEFT));

        TiltSensor.Sample s = new TiltSensor.Sample(2.0, 3.0, 4.0, 1_000L);
        assertEquals(Double.valueOf(3.0), TiltNavigation.screenVerticalRate(s, 0));
        assertEquals(Double.valueOf(-2.0), TiltNavigation.screenVerticalRate(s, 90));
        assertEquals(Double.valueOf(-3.0), TiltNavigation.screenVerticalRate(s, 180));
        assertEquals(Double.valueOf(2.0), TiltNavigation.screenVerticalRate(s, 270));
        assertNull(TiltNavigation.screenVerticalRate(s, 45));
        assertNull(TiltNavigation.screenVerticalRate(null, 0));
    }

    @Test
    public void constructorValidationAndDefaultThresholdsWorkAsExpected() {
        List<TiltNavigation.Action> actions = new ArrayList<>();
        TiltNavigation nav = TiltNavigation.withDefaults(() -> 0, actions::add);
        assertEquals(TiltNavigation.DEFAULT_TRIGGER_RAD_S, nav.triggerRadS(), 1e-9);
        assertEquals(TiltNavigation.DEFAULT_NEUTRAL_RAD_S, nav.neutralRadS(), 1e-9);
        assertEquals(TiltNavigation.DEFAULT_MAX_GAP_US, nav.maxGapUs());
        assertFalse(nav.isArmed());
        assertEquals(-1, nav.lastRotationDegrees());
        assertEquals(-1, nav.lastAngleDegrees());
        assertEquals(-1L, nav.lastTimestampUs());

        assertTrue(nav.isWithinNeutral(0.35));
        assertFalse(nav.isWithinNeutral(0.36));
        assertFalse(nav.isWithinNeutral(Double.NaN));
        assertTrue(nav.meetsTrigger(-1.5));
        assertFalse(nav.meetsTrigger(1.49));
        assertFalse(nav.meetsTrigger(Double.POSITIVE_INFINITY));

        try {
            new TiltNavigation(1.0, 1.0, 100_000L, () -> 0, actions::add);
            fail("Expected IllegalArgumentException when trigger <= neutral");
        } catch (IllegalArgumentException expected) {
            // expected
        }
        try {
            new TiltNavigation(1.5, 0.35, 0L, () -> 0, actions::add);
            fail("Expected IllegalArgumentException when maxGapUs <= 0");
        } catch (IllegalArgumentException expected) {
            // expected
        }
    }

    @Test
    public void gestureRequiresNeutralArmingFiresOnceAndReArmsAfterNeutral() {
        List<TiltNavigation.Action> actions = new ArrayList<>();
        AtomicInteger deg = new AtomicInteger(0);
        TiltNavigation nav = TiltNavigation.withDefaults(deg::get, actions::add);

        // Initial high-rate sample without prior neutral does not fire.
        nav.onSample(new TiltSensor.Sample(0.0, 2.0, 0.0, 10_000L));
        assertEquals(Collections.emptyList(), actions);
        assertFalse(nav.isArmed());

        // Neutral sample arms the detector.
        nav.onSample(new TiltSensor.Sample(0.0, 0.1, 0.0, 30_000L));
        assertTrue(nav.isArmed());
        assertEquals(0, nav.lastRotationDegrees());
        assertEquals(30_000L, nav.lastTimestampUs());

        // Positive flick fires RIGHT and disarms until another neutral sample arrives.
        nav.onSample(new TiltSensor.Sample(0.0, 1.8, 0.0, 50_000L));
        nav.onSample(new TiltSensor.Sample(0.0, 2.1, 0.0, 70_000L));
        assertEquals(Collections.singletonList(TiltNavigation.Action.RIGHT), actions);
        assertFalse(nav.isArmed());

        // Re-arm with neutral, then negative flick fires LEFT.
        nav.onSample(new TiltSensor.Sample(0.0, 0.0, 0.0, 90_000L));
        assertTrue(nav.isArmed());
        nav.onSample(new TiltSensor.Sample(0.0, -1.6, 0.0, 110_000L));
        assertEquals(Arrays.asList(TiltNavigation.Action.RIGHT, TiltNavigation.Action.LEFT), actions);
    }

    @Test
    public void gapRotationChangeClockStepBackAndDiscontinuityDisarmDetector() {
        List<TiltNavigation.Action> actions = new ArrayList<>();
        AtomicInteger deg = new AtomicInteger(0);
        TiltNavigation nav = TiltNavigation.withDefaults(deg::get, actions::add);

        // Arm at t=10_000, then stall past maxGapUs (200_000 us) -> disarms before trigger check.
        nav.onSample(new TiltSensor.Sample(0.0, 0.0, 0.0, 10_000L));
        assertTrue(nav.isArmed());
        nav.onSample(new TiltSensor.Sample(0.0, 2.0, 0.0, 250_000L));
        assertEquals(Collections.emptyList(), actions);
        assertFalse(nav.isArmed());

        // Arm at 0 deg, then rotate display to 90 deg -> disarms before trigger check.
        nav.onSample(new TiltSensor.Sample(0.0, 0.0, 0.0, 270_000L));
        assertTrue(nav.isArmed());
        deg.set(90);
        nav.onSample(new TiltSensor.Sample(-2.0, 0.0, 0.0, 290_000L));
        assertEquals(Collections.emptyList(), actions);
        assertFalse(nav.isArmed());

        // Arm at 90 deg, then clock step back resets state completely.
        nav.onSample(new TiltSensor.Sample(0.0, 0.0, 0.0, 310_000L));
        assertTrue(nav.isArmed());
        nav.onSample(new TiltSensor.Sample(-2.0, 0.0, 0.0, 300_000L));
        assertFalse(nav.isArmed());
        assertEquals(-1L, nav.lastTimestampUs());

        // Arm then discontinuity resets cleanly.
        nav.onSample(new TiltSensor.Sample(0.0, 0.0, 0.0, 400_000L));
        assertTrue(nav.isArmed());
        nav.onDiscontinuity();
        assertFalse(nav.isArmed());
        assertEquals(-1, nav.lastAngleDegrees());
    }
}
