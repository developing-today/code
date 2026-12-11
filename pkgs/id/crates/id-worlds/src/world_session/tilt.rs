//! Shared transient angular-rate input contract (#21844).

/// A single transient angular-rate observation from an activated sensor.
///
/// Axes use the right-handed, device-local frame: +X points to the device's
/// right edge, +Y points toward its top edge, and +Z points out of the screen
/// toward the user. Rates are radians per second. The timestamp is monotonic
/// microseconds since the explicit activation of this provider, not wall time
/// or a platform-specific clock origin. Adapters convert their sensor clock
/// and axis convention before constructing this value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AngularRateSample {
    pub x_rad_s: f64,
    pub y_rad_s: f64,
    pub z_rad_s: f64,
    pub elapsed_since_activation_us: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AngularRateSampleError {
    NonFiniteRate,
}

impl AngularRateSample {
    pub fn new(
        x_rad_s: f64,
        y_rad_s: f64,
        z_rad_s: f64,
        elapsed_since_activation_us: u64,
    ) -> Result<Self, AngularRateSampleError> {
        // TODO(#21844): validate the normalized rate fields.
        let _ = (x_rad_s, y_rad_s, z_rad_s, elapsed_since_activation_us);
        Err(AngularRateSampleError::NonFiniteRate)
    }
}

#[cfg(test)]
mod tests {
    use super::{AngularRateSample, AngularRateSampleError};

    #[test]
    fn normalized_sample_preserves_axes_units_and_activation_clock() {
        let sample = AngularRateSample::new(0.25, -0.5, 1.0, 42_000).unwrap();

        // Oracle: construction preserves each normalized component and the
        // activation-relative microsecond timestamp without reinterpretation.
        assert_eq!(
            sample,
            AngularRateSample {
                x_rad_s: 0.25,
                y_rad_s: -0.5,
                z_rad_s: 1.0,
                elapsed_since_activation_us: 42_000,
            }
        );
    }

    #[test]
    fn non_finite_rates_are_refused() {
        // Oracle: the contract rejects values that cannot represent physical
        // angular velocity, independent of which axis contains the value.
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            for axis in 0..3 {
                let mut rates = [0.0, 0.0, 0.0];
                rates[axis] = bad;
                assert_eq!(
                    AngularRateSample::new(rates[0], rates[1], rates[2], 0),
                    Err(AngularRateSampleError::NonFiniteRate),
                );
            }
        }
    }
}
