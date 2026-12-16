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
    x_rad_s: f64,
    y_rad_s: f64,
    z_rad_s: f64,
    elapsed_since_activation_us: u64,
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
        if !x_rad_s.is_finite() || !y_rad_s.is_finite() || !z_rad_s.is_finite() {
            return Err(AngularRateSampleError::NonFiniteRate);
        }
        Ok(Self {
            x_rad_s,
            y_rad_s,
            z_rad_s,
            elapsed_since_activation_us,
        })
    }

    pub fn x_rad_s(&self) -> f64 {
        self.x_rad_s
    }

    pub fn y_rad_s(&self) -> f64 {
        self.y_rad_s
    }

    pub fn z_rad_s(&self) -> f64 {
        self.z_rad_s
    }

    pub fn elapsed_since_activation_us(&self) -> u64 {
        self.elapsed_since_activation_us
    }
}

#[cfg(test)]
mod tests {
    use super::{AngularRateSample, AngularRateSampleError};
    use proptest::prelude::*;

    #[test]
    fn normalized_sample_preserves_axes_units_and_activation_clock() {
        let sample = AngularRateSample::new(0.25, -0.5, 1.0, 42_000)
            .expect("finite normalized sample should be accepted");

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

    proptest! {
        #[test]
        fn every_finite_rate_triple_is_preserved(
            x in any::<f64>().prop_filter("finite angular rate", |v| v.is_finite()),
            y in any::<f64>().prop_filter("finite angular rate", |v| v.is_finite()),
            z in any::<f64>().prop_filter("finite angular rate", |v| v.is_finite()),
            elapsed_us in any::<u64>(),
        ) {
            let sample = AngularRateSample::new(x, y, z, elapsed_us)
                .map_err(|error| TestCaseError::fail(format!("finite sample rejected: {error:?}")))?;

            // Oracle: the normalized contract is an identity mapping for all
            // finite axis rates and every activation-relative timestamp.
            prop_assert_eq!(sample.x_rad_s(), x);
            prop_assert_eq!(sample.y_rad_s(), y);
            prop_assert_eq!(sample.z_rad_s(), z);
            prop_assert_eq!(sample.elapsed_since_activation_us(), elapsed_us);
        }
    }
}
