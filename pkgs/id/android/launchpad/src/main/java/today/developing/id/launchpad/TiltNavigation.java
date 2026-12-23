package today.developing.id.launchpad;

/**
 * Screen-relative tilt gestures as one logical left or right step (#21844).
 *
 * <p>The Android port of {@code web/src/input/tilt-navigation.ts}, with the same
 * rules, so a trace gives the same steps on both shells. The rate about the
 * screen's vertical axis is taken from the device-local sample using the display
 * rotation in exact quarter turns. A step fires when that rate, having first
 * settled within {@code neutralRadS}, reaches {@code triggerRadS}; it then needs
 * another neutral reading before the next step. This detects a motion gesture,
 * not the device's absolute attitude. A gap longer than {@code maxGapUs}, a
 * rotation change, a clock step back or a discontinuity disarms it. Callers
 * choose the thresholds; none are implied here.
 */
public final class TiltNavigation implements TiltSensor.Listener {
    /** The logical action a gesture produces. */
    public enum Action { LEFT, RIGHT }

    /** Receives the logical actions; the caller maps them to its existing actions. */
    public interface Navigator {
        void navigate(Action action);
    }

    /** Supplies the current display rotation in degrees: 0, 90, 180 or 270. */
    public interface Rotation {
        int degrees();
    }

    private final double triggerRadS;
    private final double neutralRadS;
    private final long maxGapUs;
    private final Rotation rotation;
    private final Navigator navigator;
    private long lastTime = -1;
    private int lastAngle = -1;
    private boolean armed;

    public TiltNavigation(double triggerRadS, double neutralRadS, long maxGapUs,
            Rotation rotation, Navigator navigator) {
        if (Double.isNaN(triggerRadS) || Double.isInfinite(triggerRadS)
                || Double.isNaN(neutralRadS) || Double.isInfinite(neutralRadS)
                || neutralRadS < 0 || triggerRadS <= neutralRadS || maxGapUs <= 0) {
            throw new IllegalArgumentException("Invalid tilt-navigation thresholds or sample gap");
        }
        if (rotation == null || navigator == null) throw new IllegalArgumentException("rotation and navigator");
        this.triggerRadS = triggerRadS;
        this.neutralRadS = neutralRadS;
        this.maxGapUs = maxGapUs;
        this.rotation = rotation;
        this.navigator = navigator;
    }

    /**
     * The rate about the screen's vertical axis. The screen's vertical basis is
     * (-sin(angle), cos(angle)) in the device's x/y plane; exact quarter turns
     * keep zero-valued axes free of residuals. Null for any other angle.
     */
    static Double screenVerticalRate(TiltSensor.Sample sample, int angleDeg) {
        switch (angleDeg) {
            case 0: return sample.yRadS;
            case 90: return -sample.xRadS;
            case 180: return -sample.yRadS;
            case 270: return sample.xRadS;
            default: return null;
        }
    }

    /** Map one sample; returns the action it fires, or null. */
    Action accept(TiltSensor.Sample sample, int angleDeg) {
        if (sample == null) {
            reset();
            return null;
        }
        Double rate = screenVerticalRate(sample, angleDeg);
        long time = sample.elapsedSinceActivationUs;
        if (rate == null || rate.isNaN() || rate.isInfinite() || time < 0
                || (lastTime >= 0 && time <= lastTime)) {
            reset();
            return null;
        }
        if (lastTime < 0 || lastAngle != angleDeg || time - lastTime > maxGapUs) armed = false;
        lastTime = time;
        lastAngle = angleDeg;
        double magnitude = Math.abs(rate);
        if (magnitude <= neutralRadS) {
            armed = true;
            return null;
        }
        if (!armed || magnitude < triggerRadS) return null;
        armed = false;
        return rate > 0 ? Action.RIGHT : Action.LEFT;
    }

    /** Forget the motion so far; the next step needs a fresh neutral reading. */
    public void reset() {
        lastTime = -1;
        lastAngle = -1;
        armed = false;
    }

    @Override public void onSample(TiltSensor.Sample sample) {
        Action action = accept(sample, rotation.degrees());
        if (action != null) navigator.navigate(action);
    }

    @Override public void onDiscontinuity() {
        reset();
    }
}
