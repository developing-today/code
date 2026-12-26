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
 * Pure JVM unit tests for TiltNavigation gesture arming, quarter-turn rotation mapping,
 * gap/discontinuity disarming, and threshold validation (#21844).
 */
public final class TiltNavigation1926zTest {
    @Test
    public void quarterTurnRotationAndFocusHelpersMatchExactMappings() {
        assertTrue(TiltNavigation.isValidQuarterTurn(0));
        assertTrue(TiltNavigation.isValidQuarterTurn(90));
        assertTrue(TiltNavigation.isValidQuarterTurn(180));
        assertTrue(TiltNavigation.isValidQuarterTurn(270));
        assertFalse(TiltNavigation.isValidQuarterTurn(45));

        assertEquals(0, TiltNavigation.degreesForSurfaceRotation(0));
        assertEquals(90, TiltNavigation.degreesForSurfaceRotation(1));
        assertEquals(180, TiltNavigation.degreesForSurfaceRotation(2));
        assertEquals(270, TiltNavigation.degreesForSurfaceRotation(3));
        assertEquals(-1, TiltNavigation.degreesForSurfaceRotation(4));

        assertEquals(0, TiltNavigation.surfaceRotationForDegrees(0));
        assertEquals(3, TiltNavigation.surfaceRotationForDegrees(270));
        assertEquals(-1, TiltNavigation.surfaceRotationForDegrees(15));

        assertEquals(270, TiltNavigation.normalizeDegrees(-90));
        assertEquals(90, TiltNavigation.normalizeDegrees(450));
        assertEquals(-1, TiltNavigation.normalizeDegrees(30));

        assertEquals(TiltNavigation.FOCUS_FORWARD, TiltNavigation.focusDirection(TiltNavigation.Action.RIGHT));
        assertEquals(TiltNavigation.FOCUS_BACKWARD, TiltNavigation.focusDirection(TiltNavigation.Action.LEFT));
    }

    @Test
    public void neutralThenFlickFiresSingleStepAndRequiresReArming() {
        List<TiltNavigation.Action> actions = new ArrayList<>();
        TiltNavigation nav = TiltNavigation.withDefaults(() -> 0, actions::add);

        assertFalse(nav.isArmed());
        assertTrue(nav.isWithinNeutral(0.2));
        assertFalse(nav.isWithinNeutral(Double.NaN));
        assertTrue(nav.meetsTrigger(1.5));
        assertFalse(nav.meetsTrigger(1.4));

        // Unarmed flick does not fire
        nav.onSample(new TiltSensor.Sample(0.0, 2.0, 0.0, 10_000L));
        assertTrue(actions.isEmpty());

        // Neutral arms, positive flick fires RIGHT and disarms
        nav.onSample(new TiltSensor.Sample(0.0, 0.1, 0.0, 30_000L));
        assertTrue(nav.isArmed());
        nav.onSample(new TiltSensor.Sample(0.0, 2.0, 0.0, 50_000L));
        assertFalse(nav.isArmed());
        assertEquals(1, actions.size());
        assertEquals(TiltNavigation.Action.RIGHT, actions.get(0));

        // Second consecutive flick without neutral is ignored
        nav.onSample(new TiltSensor.Sample(0.0, -2.0, 0.0, 70_000L));
        assertEquals(1, actions.size());

        // Neutral re-arms, negative flick fires LEFT
        nav.onSample(new TiltSensor.Sample(0.0, 0.0, 0.0, 90_000L));
        nav.onSample(new TiltSensor.Sample(0.0, -1.8, 0.0, 110_000L));
        assertEquals(2, actions.size());
        assertEquals(TiltNavigation.Action.LEFT, actions.get(1));
    }

    @Test
    public void gapRotationChangeAndDiscontinuityDisarmDetector() {
        TiltNavigation nav = TiltNavigation.withDefaults(() -> 0, action -> {});
        assertNull(nav.accept(new TiltSensor.Sample(0.0, 0.0, 0.0, 10_000L), 0));
        assertTrue(nav.isArmed());

        // Gap > DEFAULT_MAX_GAP_US disarms
        assertNull(nav.accept(new TiltSensor.Sample(0.0, 2.5, 0.0, 10_000L + TiltNavigation.DEFAULT_MAX_GAP_US + 1L), 0));
        assertFalse(nav.isArmed());

        // Rotation change disarms and maps 90 deg to -xRadS
        assertNull(nav.accept(new TiltSensor.Sample(0.0, 0.0, 0.0, 300_000L), 90));
        assertTrue(nav.isArmed());
        assertEquals(TiltNavigation.Action.RIGHT, nav.accept(new TiltSensor.Sample(-2.0, 0.0, 0.0, 320_000L), 90));

        nav.onDiscontinuity();
        assertEquals(-1, nav.lastAngleDegrees());
        assertEquals(-1L, nav.lastTimestampUs());
        assertFalse(nav.isArmed());

        try {
            new TiltNavigation(0.3, 0.5, 100_000L, () -> 0, a -> {});
            fail("Expected IllegalArgumentException when triggerRadS <= neutralRadS");
        } catch (IllegalArgumentException expected) {
            // expected
        }
    }
}
