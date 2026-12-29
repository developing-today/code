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
    /**
     * Provisional Launchpad thresholds: a deliberate wrist flick passes 1.5 rad/s
     * while holding a phone to read stays well under 0.35 rad/s. At
     * {@code SENSOR_DELAY_GAME} readings arrive about every 20 ms, so a 200 ms
     * gap means the stream stalled. #21844 replaces these with values measured
     * from recorded traces.
     */
    public static final double DEFAULT_TRIGGER_RAD_S = 1.5;
    public static final double DEFAULT_NEUTRAL_RAD_S = 0.35;
    public static final long DEFAULT_MAX_GAP_US = 200_000L;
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
    /** Creates a {@link TiltNavigation} using the provisional Launchpad defaults. */
    public static TiltNavigation withDefaults(Rotation rotation, Navigator navigator) {
        return new TiltNavigation(DEFAULT_TRIGGER_RAD_S, DEFAULT_NEUTRAL_RAD_S, DEFAULT_MAX_GAP_US,
                rotation, navigator);
    }
    public double triggerRadS() { return triggerRadS; }
    public double neutralRadS() { return neutralRadS; }
    public long maxGapUs() { return maxGapUs; }
    /** True when a neutral reading has armed the detector for the next gesture step. */
    public boolean isArmed() {
        return armed;
    }
    /** Last accepted display rotation in degrees (0, 90, 180, 270), or -1 when reset/uninitialized. */
    public int lastRotationDegrees() { return lastAngle; }
    static boolean isValidQuarterTurn(int angleDeg) {
        return angleDeg == 0 || angleDeg == 90 || angleDeg == 180 || angleDeg == 270;
    }
    /**
     * The rate about the screen's vertical axis. The screen's vertical basis is
     * (-sin(angle), cos(angle)) in the device's x/y plane; exact quarter turns
     * keep zero-valued axes free of residuals. Null for any other angle.
     */
    static Double screenVerticalRate(TiltSensor.Sample sample, int angleDeg) {
        if (sample == null) return null;
        switch (angleDeg) {
            case 0: return sample.yRadS;
            case 90: return -sample.xRadS;
            case 180: return -sample.yRadS;
            case 270: return sample.xRadS;
            default: return null;
        }
    }
    /**
     * Degrees for an Android {@code Surface.ROTATION_*} value (0..3), or -1 for
     * any other value, which {@link #screenVerticalRate} treats as no axis.
     */
    static int degreesForSurfaceRotation(int surfaceRotation) {
        return surfaceRotation >= 0 && surfaceRotation <= 3 ? surfaceRotation * 90 : -1;
    }
    /** The keyboard focus direction a step stands for: Tab forward, Shift+Tab back. */
    static int focusDirection(Action action) {
        if (action == null) throw new IllegalArgumentException("action");
        return action == Action.RIGHT ? FOCUS_FORWARD : FOCUS_BACKWARD;
    }
    /** {@code View.FOCUS_FORWARD} and {@code View.FOCUS_BACKWARD}, without Android on the JVM. */
    static final int FOCUS_BACKWARD = 0x00000001;
    static final int FOCUS_FORWARD = 0x00000002;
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
    @Override public void onSample(TiltSensor.Sample sample) {
        Action action = accept(sample, rotation.degrees());
        if (action != null) navigator.navigate(action);
    }
    @Override public void onDiscontinuity() {
        reset();
    }
    /**
     * Normalize an arbitrary multiple of 90 degrees into {@code 0, 90, 180, 270},
     * or return {@code -1} for any non-quarter-turn angle.
     */
    static int normalizeDegrees(int degrees) {
        if (degrees % 90 != 0) return -1;
        int mod = degrees % 360;
        return mod < 0 ? mod + 360 : mod;
    }
    /** Last accepted display rotation in degrees, or {@code -1} when reset. */
    public int lastAngleDegrees() {
        return lastAngle;
    }
    /** Timestamp of the last accepted sample in microseconds, or {@code -1} when reset. */
    public long lastTimestampUs() {
        return lastTime;
    }
    /** True when a finite angular rate falls within this detector's neutral deadband. */
    public boolean isWithinNeutral(double rateRadS) {
        return !Double.isNaN(rateRadS) && !Double.isInfinite(rateRadS)
                && Math.abs(rateRadS) <= neutralRadS;
    }
    /** True when a finite angular rate meets or exceeds this detector's trigger threshold. */
    public boolean meetsTrigger(double rateRadS) {
        return !Double.isNaN(rateRadS) && !Double.isInfinite(rateRadS)
                && Math.abs(rateRadS) >= triggerRadS;
    }
    /** Inverse of {@link #degreesForSurfaceRotation}: maps 0/90/180/270 to 0..3, or -1 otherwise. */
    static int surfaceRotationForDegrees(int angleDeg) {
        return isValidQuarterTurn(angleDeg) ? angleDeg / 90 : -1;
    }
    /** Forget the motion so far; the next step needs a fresh neutral reading. */
    public void reset() {
        lastTime = -1;
        lastAngle = -1;
        armed = false;
    }

}
