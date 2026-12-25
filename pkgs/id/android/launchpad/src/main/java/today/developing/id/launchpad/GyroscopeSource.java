package today.developing.id.launchpad;

import android.hardware.Sensor;
import android.hardware.SensorEvent;
import android.hardware.SensorEventListener;
import android.hardware.SensorManager;

/**
 * Android gyroscope behind {@link TiltSensor} (#21844).
 *
 * <p>Registers {@code Sensor.TYPE_GYROSCOPE} at {@code SENSOR_DELAY_GAME}, which
 * stays below the 200 Hz rate that needs the {@code HIGH_SAMPLING_RATE_SENSORS}
 * permission, so no permission prompt exists; "refused" means the platform
 * declined the registration. Readings are handed over unchanged with their event
 * timestamp, the sensor's elapsed-realtime nanoseconds.
 */
public final class GyroscopeSource implements TiltSensor.Source, SensorEventListener {
    private final SensorManager manager;
    private final Sensor gyroscope;
    private TiltSensor sink;

    public GyroscopeSource(SensorManager manager) {
        this.manager = manager;
        this.gyroscope = manager == null ? null : manager.getDefaultSensor(Sensor.TYPE_GYROSCOPE);
    }

    @Override public boolean available() {
        return gyroscope != null;
    }

    @Override public boolean start(TiltSensor sink) {
        if (gyroscope == null) return false;
        this.sink = sink;
        boolean registered = manager.registerListener(this, gyroscope, SensorManager.SENSOR_DELAY_GAME);
        if (!registered) this.sink = null;
        return registered;
    }

    @Override public void stop() {
        if (manager != null) manager.unregisterListener(this);
        sink = null;
    }

    @Override public void onSensorChanged(SensorEvent event) {
        TiltSensor target = sink;
        if (target != null && event.sensor != null && event.sensor.getType() == Sensor.TYPE_GYROSCOPE) {
            target.deliver(event.values, event.timestamp);
        }
    }

    @Override public void onAccuracyChanged(Sensor sensor, int accuracy) {}
}
