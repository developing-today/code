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

/// Why an [`AngularRateSample`] could not be constructed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AngularRateSampleError {
    /// One or more angular-rate axes carried `NaN` or an infinite value.
    NonFiniteRate,
}

impl std::fmt::Display for AngularRateSampleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NonFiniteRate => write!(f, "angular rate sample contains a non-finite axis"),
        }
    }
}

impl std::error::Error for AngularRateSampleError {}

impl AngularRateSample {
    /// Construct a normalized angular-rate sample from finite per-axis rates
    /// (radians per second) and an activation-relative monotonic timestamp.
    ///
    /// # Errors
    ///
    /// Returns [`AngularRateSampleError::NonFiniteRate`] if any axis is `NaN`
    /// or infinite.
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

    /// Angular rate around the device +X axis, in radians per second.
    #[must_use]
    pub fn x_rad_s(&self) -> f64 {
        self.x_rad_s
    }

    /// Angular rate around the device +Y axis, in radians per second.
    #[must_use]
    pub fn y_rad_s(&self) -> f64 {
        self.y_rad_s
    }

    /// Angular rate around the device +Z axis, in radians per second.
    #[must_use]
    pub fn z_rad_s(&self) -> f64 {
        self.z_rad_s
    }

    /// Monotonic microseconds elapsed since provider activation.
    #[must_use]
    pub fn elapsed_since_activation_us(&self) -> u64 {
        self.elapsed_since_activation_us
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::{AngularRateSample, AngularRateSampleError};
    use proptest::prelude::*;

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

    proptest! {
        #[test]
        fn every_finite_rate_triple_is_preserved(
            x in any::<f64>().prop_filter("finite angular rate", |v| v.is_finite()),
            y in any::<f64>().prop_filter("finite angular rate", |v| v.is_finite()),
            z in any::<f64>().prop_filter("finite angular rate", |v| v.is_finite()),
            elapsed_us in any::<u64>(),
        ) {
            let sample = AngularRateSample::new(x, y, z, elapsed_us).unwrap();

            // Oracle: the normalized contract is an identity mapping for all
            // finite axis rates and every activation-relative timestamp.
            prop_assert_eq!(sample.x_rad_s(), x);
            prop_assert_eq!(sample.y_rad_s(), y);
            prop_assert_eq!(sample.z_rad_s(), z);
            prop_assert_eq!(sample.elapsed_since_activation_us(), elapsed_us);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptest_invariants {
    use proptest::prelude::*;

    use super::{AngularRateSample, AngularRateSampleError};

    fn finite_f64() -> impl Strategy<Value = f64> {
        any::<f64>().prop_filter("finite f64", |v| v.is_finite())
    }

    fn non_finite_f64() -> impl Strategy<Value = f64> {
        prop_oneof![
            Just(f64::NAN),
            Just(f64::INFINITY),
            Just(f64::NEG_INFINITY),
        ]
    }

    proptest! {
        #[test]
        fn any_non_finite_component_is_rejected_regardless_of_other_axes(
            a in finite_f64(),
            b in finite_f64(),
            bad in non_finite_f64(),
            axis in 0usize..3,
            elapsed_us in any::<u64>(),
        ) {
            let (x, y, z) = match axis {
                0 => (bad, a, b),
                1 => (a, bad, b),
                _ => (a, b, bad),
            };
            prop_assert_eq!(
                AngularRateSample::new(x, y, z, elapsed_us),
                Err(AngularRateSampleError::NonFiniteRate)
            );
        }

        #[test]
        fn signed_zero_and_extreme_finite_rates_are_accepted_and_preserved(
            idx_x in 0usize..6,
            idx_y in 0usize..6,
            idx_z in 0usize..6,
            elapsed_us in any::<u64>(),
        ) {
            const SPECIALS: [f64; 6] = [
                0.0,
                -0.0,
                f64::MIN_POSITIVE,
                -f64::MIN_POSITIVE,
                f64::MAX,
                f64::MIN,
            ];
            let x = SPECIALS[idx_x];
            let y = SPECIALS[idx_y];
            let z = SPECIALS[idx_z];
            let sample = AngularRateSample::new(x, y, z, elapsed_us)
                .expect("special finite rates must be accepted");
            prop_assert!(sample.x_rad_s().is_finite());
            prop_assert!(sample.y_rad_s().is_finite());
            prop_assert!(sample.z_rad_s().is_finite());
            prop_assert_eq!(sample.x_rad_s(), x);
            prop_assert_eq!(sample.y_rad_s(), y);
            prop_assert_eq!(sample.z_rad_s(), z);
            prop_assert_eq!(sample.elapsed_since_activation_us(), elapsed_us);
        }

        #[test]
        fn valid_samples_have_reflexive_and_symmetric_equality(
            x1 in finite_f64(),
            y1 in finite_f64(),
            z1 in finite_f64(),
            t1 in any::<u64>(),
            x2 in finite_f64(),
            y2 in finite_f64(),
            z2 in finite_f64(),
            t2 in any::<u64>(),
        ) {
            let s1 = AngularRateSample::new(x1, y1, z1, t1).expect("finite s1");
            let s2 = AngularRateSample::new(x2, y2, z2, t2).expect("finite s2");
            prop_assert_eq!(s1, s1);
            prop_assert_eq!(s2, s2);
            prop_assert_eq!(s1 == s2, s2 == s1);
            prop_assert!(!AngularRateSampleError::NonFiniteRate.to_string().is_empty());
        }
    }
}
