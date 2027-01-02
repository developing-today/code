//! Edge property-based tests for `id_worlds::world_session::tilt`.

use std::error::Error as _;

use id_worlds::world_session::{AngularRateSample, AngularRateSampleError};
use proptest::prelude::*;

fn finite_rate() -> impl Strategy<Value = f64> {
    any::<f64>().prop_filter("finite angular rate", |v| v.is_finite())
}

fn non_finite_rate() -> impl Strategy<Value = f64> {
    prop_oneof![Just(f64::NAN), Just(f64::INFINITY), Just(f64::NEG_INFINITY)]
}

proptest! {
    #[test]
    fn finite_rates_preserve_exact_bits_and_timestamp(
        x in finite_rate(),
        y in finite_rate(),
        z in finite_rate(),
        elapsed_us in any::<u64>(),
    ) {
        let built = AngularRateSample::new(x, y, z, elapsed_us);
        prop_assert!(built.is_ok());
        if let Ok(sample) = built {
            prop_assert_eq!(sample.x_rad_s().to_bits(), x.to_bits());
            prop_assert_eq!(sample.y_rad_s().to_bits(), y.to_bits());
            prop_assert_eq!(sample.z_rad_s().to_bits(), z.to_bits());
            prop_assert_eq!(sample.elapsed_since_activation_us(), elapsed_us);
            let copied = sample;
            prop_assert_eq!(copied, sample);
            let rendered = format!("{:?}", sample);
            prop_assert!(!rendered.is_empty());
        }
    }

    #[test]
    fn non_finite_axis_is_always_refused(
        x in finite_rate(),
        y in finite_rate(),
        z in finite_rate(),
        bad in non_finite_rate(),
        axis in 0_usize..3_usize,
        elapsed_us in any::<u64>(),
    ) {
        let (rx, ry, rz) = match axis {
            0 => (bad, y, z),
            1 => (x, bad, z),
            _ => (x, y, bad),
        };
        let err = AngularRateSample::new(rx, ry, rz, elapsed_us);
        prop_assert_eq!(err, Err(AngularRateSampleError::NonFiniteRate));
        if let Err(sample_err) = err {
            prop_assert!(!sample_err.to_string().is_empty());
            prop_assert!(sample_err.source().is_none());
        }
    }

    #[test]
    fn signed_zero_axes_are_accepted_and_compare_equal(
        neg_x in any::<bool>(),
        neg_y in any::<bool>(),
        neg_z in any::<bool>(),
        elapsed_us in any::<u64>(),
    ) {
        let x = if neg_x { -0.0_f64 } else { 0.0_f64 };
        let y = if neg_y { -0.0_f64 } else { 0.0_f64 };
        let z = if neg_z { -0.0_f64 } else { 0.0_f64 };

        let signed = AngularRateSample::new(x, y, z, elapsed_us);
        let positive = AngularRateSample::new(0.0_f64, 0.0_f64, 0.0_f64, elapsed_us);
        prop_assert!(signed.is_ok());
        prop_assert!(positive.is_ok());
        if let (Ok(lhs), Ok(rhs)) = (signed, positive) {
            prop_assert_eq!(lhs, rhs);
        }
    }
}
