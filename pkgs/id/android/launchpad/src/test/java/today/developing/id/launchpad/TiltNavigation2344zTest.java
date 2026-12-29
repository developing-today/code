package today.developing.id.launchpad;

import org.junit.Test;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

import static org.junit.Assert.*;

public class TiltNavigation2344zTest {
    @Test
    public void rejectsInvalidThresholdsAndNullCallbacks() {
        TiltNavigation.Rotation rot = () -> 0;
        TiltNavigation.Navigator nav = action -> {};
        assertThrows(IllegalArgumentException.class, () -> new TiltNavigation(0.3, 0.5, 100_000L, rot, nav));
        assertThrows(IllegalArgumentException.class, () -> new TiltNavigation(1.5, -0.1, 100_000L, rot, nav));
        assertThrows(IllegalArgumentException.class, () -> new TiltNavigation(1.5, 0.35, 0L, rot, nav));
        assertThrows(IllegalArgumentException.class, () -> new TiltNavigation(Double.NaN, 0.35, 100_000L, rot, nav));
        assertThrows(IllegalArgumentException.class, () -> new TiltNavigation(1.5, 0.35, 100_000L, null, nav));
        assertThrows(IllegalArgumentException.class, () -> new TiltNavigation(1.5, 0.35, 100_000L, rot, null));
    }

    @Test
    public void rotationHelpersAndFocusDirectionMatchContract() {
        assertEquals(0, TiltNavigation.degreesForSurfaceRotation(0));
        assertEquals(90, TiltNavigation.degreesForSurfaceRotation(1));
        assertEquals(180, TiltNavigation.degreesForSurfaceRotation(2));
        assertEquals(270, TiltNavigation.degreesForSurfaceRotation(3));
        assertEquals(-1, TiltNavigation.degreesForSurfaceRotation(4));
        assertEquals(-1, TiltNavigation.degreesForSurfaceRotation(-1));

        assertEquals(0, TiltNavigation.surfaceRotationForDegrees(0));
        assertEquals(3, TiltNavigation.surfaceRotationForDegrees(270));
        assertEquals(-1, TiltNavigation.surfaceRotationForDegrees(45));

        assertEquals(270, TiltNavigation.normalizeDegrees(-90));
        assertEquals(90, TiltNavigation.normalizeDegrees(450));
        assertEquals(-1, TiltNavigation.normalizeDegrees(30));

        assertEquals(TiltNavigation.FOCUS_FORWARD, TiltNavigation.focusDirection(TiltNavigation.Action.RIGHT));
        assertEquals(TiltNavigation.FOCUS_BACKWARD, TiltNavigation.focusDirection(TiltNavigation.Action.LEFT));
        assertThrows(IllegalArgumentException.class, () -> TiltNavigation.focusDirection(null));

        TiltSensor.Sample sample = new TiltSensor.Sample(1.2, 2.5, 0.0, 10_000L);
        assertEquals(2.5, TiltNavigation.screenVerticalRate(sample, 0), 1e-9);
        assertEquals(-1.2, TiltNavigation.screenVerticalRate(sample, 90), 1e-9);
        assertEquals(-2.5, TiltNavigation.screenVerticalRate(sample, 180), 1e-9);
        assertEquals(1.2, TiltNavigation.screenVerticalRate(sample, 270), 1e-9);
        assertNull(TiltNavigation.screenVerticalRate(sample, 45));
        assertNull(TiltNavigation.screenVerticalRate(null, 0));
    }

    @Test
    public void armsOnNeutralFiresOnceAndDisarmsAcrossGapRotationOrDiscontinuity() {
        List<TiltNavigation.Action> actions = new ArrayList<>();
        int[] currentRotation = new int[]{0};
        TiltNavigation detector = TiltNavigation.withDefaults(() -> currentRotation[0], actions::add);

        assertEquals(TiltNavigation.DEFAULT_TRIGGER_RAD_S, detector.triggerRadS(), 1e-9);
        assertEquals(TiltNavigation.DEFAULT_NEUTRAL_RAD_S, detector.neutralRadS(), 1e-9);
        assertEquals(TiltNavigation.DEFAULT_MAX_GAP_US, detector.maxGapUs());
        assertFalse(detector.isArmed());
        assertTrue(detector.isWithinNeutral(0.35));
        assertFalse(detector.isWithinNeutral(Double.NaN));
        assertTrue(detector.meetsTrigger(-1.5));
        assertFalse(detector.meetsTrigger(Double.POSITIVE_INFINITY));

        // Flick before neutral does not fire.
        detector.onSample(new TiltSensor.Sample(0.0, 2.0, 0.0, 10_000L));
        assertTrue(actions.isEmpty());

        // Neutral reading arms detector; positive flick fires RIGHT and disarms.
        detector.onSample(new TiltSensor.Sample(0.0, 0.1, 0.0, 30_000L));
        assertTrue(detector.isArmed());
        detector.onSample(new TiltSensor.Sample(0.0, 1.8, 0.0, 50_000L));
        assertEquals(Arrays.asList(TiltNavigation.Action.RIGHT), actions);
        assertFalse(detector.isArmed());

        // Continued high rate without returning to neutral does not double-fire.
        detector.onSample(new TiltSensor.Sample(0.0, 2.1, 0.0, 70_000L));
        assertEquals(1, actions.size());

        // Return to neutral, then stall > maxGapUs disarms so next flick is ignored.
        detector.onSample(new TiltSensor.Sample(0.0, 0.0, 0.0, 90_000L));
        assertTrue(detector.isArmed());
        detector.onSample(new TiltSensor.Sample(0.0, -2.0, 0.0, 350_000L));
        assertEquals(1, actions.size());
        assertFalse(detector.isArmed());

        // Re-arm at 90 degrees (+X maps to -rate => LEFT), then reset on discontinuity.
        currentRotation[0] = 90;
        detector.onSample(new TiltSensor.Sample(0.1, 0.0, 0.0, 370_000L));
        assertTrue(detector.isArmed());
        assertEquals(90, detector.lastRotationDegrees());
        assertEquals(90, detector.lastAngleDegrees());
        assertEquals(370_000L, detector.lastTimestampUs());

        detector.onSample(new TiltSensor.Sample(1.9, 0.0, 0.0, 390_000L));
        assertEquals(Arrays.asList(TiltNavigation.Action.RIGHT, TiltNavigation.Action.LEFT), actions);

        detector.onDiscontinuity();
        assertFalse(detector.isArmed());
        assertEquals(-1, detector.lastRotationDegrees());
        assertEquals(-1L, detector.lastTimestampUs());
    }
}
