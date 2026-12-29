package today.developing.id.launchpad;

import org.junit.Test;

import java.util.ArrayList;
import java.util.List;

import static org.junit.Assert.*;

public final class TiltNavigationTelemetry0743zTest {
    @Test public void withDefaultsExposesProvisionalThresholdsAndTracksArmedState() {
        final List<TiltNavigation.Action> actions = new ArrayList<TiltNavigation.Action>();
        TiltNavigation nav = TiltNavigation.withDefaults(
                new TiltNavigation.Rotation() {
                    @Override public int degrees() { return 0; }
                },
                new TiltNavigation.Navigator() {
                    @Override public void navigate(TiltNavigation.Action action) { actions.add(action); }
                });

        assertEquals(TiltNavigation.DEFAULT_TRIGGER_RAD_S, nav.triggerRadS(), 0.0);
        assertEquals(TiltNavigation.DEFAULT_NEUTRAL_RAD_S, nav.neutralRadS(), 0.0);
        assertEquals(TiltNavigation.DEFAULT_MAX_GAP_US, nav.maxGapUs());
        assertFalse(nav.isArmed());
        assertEquals(-1, nav.lastRotationDegrees());

        // Neutral sample arms the detector and records the quarter-turn rotation.
        nav.onSample(new TiltSensor.Sample(0.0, 0.1, 0.0, 10_000L));
        assertTrue(nav.isArmed());
        assertEquals(0, nav.lastRotationDegrees());
        assertTrue(actions.isEmpty());

        // Deliberate wrist flick fires RIGHT and disarms until neutral returns.
        nav.onSample(new TiltSensor.Sample(0.0, 2.0, 0.0, 30_000L));
        assertFalse(nav.isArmed());
        assertEquals(1, actions.size());
        assertEquals(TiltNavigation.Action.RIGHT, actions.get(0));

        nav.onDiscontinuity();
        assertFalse(nav.isArmed());
        assertEquals(-1, nav.lastRotationDegrees());
    }

    @Test public void quarterTurnPredicateMatchesScreenVerticalRateAngles() {
        assertTrue(TiltNavigation.isValidQuarterTurn(0));
        assertTrue(TiltNavigation.isValidQuarterTurn(90));
        assertTrue(TiltNavigation.isValidQuarterTurn(180));
        assertTrue(TiltNavigation.isValidQuarterTurn(270));
        assertFalse(TiltNavigation.isValidQuarterTurn(-90));
        assertFalse(TiltNavigation.isValidQuarterTurn(45));
        assertFalse(TiltNavigation.isValidQuarterTurn(360));
    }
}
