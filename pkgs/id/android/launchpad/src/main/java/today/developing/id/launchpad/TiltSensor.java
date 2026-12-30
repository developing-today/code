package today.developing.id.launchpad;

import java.util.ArrayList;
import java.util.List;

/**
 * Opt-in angular-rate provider for the Launchpad (#21844).
 *
 * <p>Produces the shared transient sample that
 * {@code id_worlds::world_session::tilt::AngularRateSample} defines: right-handed
 * device-local axes (+X toward the right edge, +Y toward the top edge, +Z out of
 * the screen toward the user), radians per second, and a timestamp in monotonic
 * microseconds since this provider's explicit activation.
 *
 * <p>Android's {@code Sensor.TYPE_GYROSCOPE} already reports radians per second in
 * exactly that device-local frame, and the frame does not turn with the display,
 * so normalization keeps the axes and converts only the clock: the event's
 * nanosecond timestamp becomes microseconds since activation. The screen's
 * rotation is applied later, by {@link TiltNavigation}.
 *
 * <p>The provider never starts by itself. {@link #activate} is the explicit user
 * opt-in; {@link #stop} (from {@code onPause}) ends the session, and a resumed
 * activity starts inactive again. Samples stay in memory and reach only the
 * registered listeners. This class has no Android dependency so it tests on the
 * JVM; {@link GyroscopeSource} is the Android sensor glue.
 */
public final class TiltSensor {
    /** One normalized angular-rate observation. */
    public static final class Sample {
        public final double xRadS;
        public final double yRadS;
        public final double zRadS;
        public final long elapsedSinceActivationUs;

        Sample(double xRadS, double yRadS, double zRadS, long elapsedSinceActivationUs) {
            this.xRadS = xRadS;
            this.yRadS = yRadS;
            this.zRadS = zRadS;
            this.elapsedSinceActivationUs = elapsedSinceActivationUs;
        }

        @Override public boolean equals(Object other) {
            if (!(other instanceof Sample)) return false;
            Sample o = (Sample) other;
            return Double.compare(xRadS, o.xRadS) == 0
                    && Double.compare(yRadS, o.yRadS) == 0
                    && Double.compare(zRadS, o.zRadS) == 0
                    && elapsedSinceActivationUs == o.elapsedSinceActivationUs;
        }

        @Override public int hashCode() {
            long bits = Double.doubleToLongBits(xRadS) * 31
                    + Double.doubleToLongBits(yRadS) * 17
                    + Double.doubleToLongBits(zRadS) + elapsedSinceActivationUs;
            return (int) (bits ^ (bits >>> 32));
        }

        @Override public String toString() {
            return "Sample(" + xRadS + ", " + yRadS + ", " + zRadS + " rad/s @ "
                    + elapsedSinceActivationUs + " us)";
        }
    }

    /** Receives samples and the ends of sample runs. */
    public interface Listener {
        /** A usable sample, strictly later than the previous one in this session. */
        void onSample(Sample sample);

        /**
         * The run of samples broke: an unusable reading, a clock step backwards, or
         * the end of the session. A consumer that tracks motion should reset.
         */
        void onDiscontinuity();
    }

    /** The platform sensor behind the provider. */
    public interface Source {
        /** Whether the device has a gyroscope at all. */
        boolean available();

        /**
         * Start delivering readings to {@link TiltSensor#deliver}. Returns false when
         * the platform refused the registration.
         */
        boolean start(TiltSensor sink);

        /** Stop delivering readings. Safe to call when not started. */
        void stop();
    }

    /** How an {@link #activate} request ended. */
    public enum Activation {
        /** Readings are flowing. */
        ACTIVE,
        /** The device has no gyroscope. */
        UNAVAILABLE,
        /** The platform refused to start the sensor. */
        REFUSED
    }

    private final Source source;
    private final List<Listener> listeners = new ArrayList<Listener>();
    private boolean active;
    private long activationNanos;
    private long lastElapsedUs = -1;

    public TiltSensor(Source source) {
        if (source == null) throw new IllegalArgumentException("source");
        this.source = source;
    }

    /**
     * Convert one gyroscope reading. Returns null when it cannot be a sample: fewer
     * than three axes, a non-finite rate, or a timestamp before activation.
     */
    static Sample normalize(float[] values, long eventNanos, long activationNanos) {
        if (values == null || values.length < 3) return null;
        float x = values[0], y = values[1], z = values[2];
        if (!isFinite(x) || !isFinite(y) || !isFinite(z)) return null;
        if (eventNanos < activationNanos) return null;
        return new Sample(x, y, z, (eventNanos - activationNanos) / 1_000L);
    }

    private static boolean isFinite(float value) {
        return !Float.isNaN(value) && !Float.isInfinite(value);
    }

    /** Add a listener; adding the same one twice keeps one registration. */
    public void addListener(Listener listener) {
        if (listener != null && !listeners.contains(listener)) listeners.add(listener);
    }

    public void removeListener(Listener listener) {
        listeners.remove(listener);
    }

    public boolean isActive() {
        return active;
    }

    /**
     * Start a session on the user's explicit request. {@code nowNanos} is the
     * sensor clock now, {@code SystemClock.elapsedRealtimeNanos()} on Android.
     */
    public Activation activate(long nowNanos) {
        if (active) return Activation.ACTIVE;
        if (!source.available()) return Activation.UNAVAILABLE;
        activationNanos = nowNanos;
        lastElapsedUs = -1;
        active = true;
        if (!source.start(this)) {
            active = false;
            return Activation.REFUSED;
        }
        return Activation.ACTIVE;
    }

    /** End the session: on pause, on the user's toggle, or when the view goes. */
    public void stop() {
        if (!active) return;
        active = false;
        source.stop();
        lastElapsedUs = -1;
        discontinuity();
    }

    /** One raw reading from the {@link Source}. Ignored unless a session is active. */
    public void deliver(float[] values, long eventNanos) {
        if (!active) return;
        Sample sample = normalize(values, eventNanos, activationNanos);
        if (sample == null) {
            discontinuity();
            return;
        }
        long elapsed = sample.elapsedSinceActivationUs;
        // A reading at the same instant as the last carries no new motion.
        if (elapsed == lastElapsedUs) return;
        if (elapsed < lastElapsedUs) {
            // The sensor clock stepped back: start a new run from here.
            lastElapsedUs = elapsed;
            discontinuity();
            return;
        }
        lastElapsedUs = sample.elapsedSinceActivationUs;
        for (Listener listener : new ArrayList<Listener>(listeners)) listener.onSample(sample);
    }

    private void discontinuity() {
        for (Listener listener : new ArrayList<Listener>(listeners)) listener.onDiscontinuity();
    }
}
