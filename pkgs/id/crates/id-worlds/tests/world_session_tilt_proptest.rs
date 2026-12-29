#![allow(missing_docs)]

use id_worlds::world_session::{AngularRateSample, AngularRateSampleError};
use proptest::prelude::*;

fn finite_rate() -> impl Strategy<Value = f64> {
    any::<f64>().prop_filter("finite f64", |v| v.is_finite())
}

fn non_finite_rate() -> impl Strategy<Value = f64> {
    prop_oneof![Just(f64::NAN), Just(f64::INFINITY), Just(f64::NEG_INFINITY)]
}

proptest! {
    #[test]
    fn angular_rate_sample_roundtrips_all_finite_axes_and_timestamp(
        x in finite_rate(),
        y in finite_rate(),
        z in finite_rate(),
        elapsed_us in any::<u64>(),
    ) {
        let res = AngularRateSample::new(x, y, z, elapsed_us);
        prop_assert!(res.is_ok());
        if let Ok(sample) = res {
            prop_assert_eq!(sample.x_rad_s().to_bits(), x.to_bits());
            prop_assert_eq!(sample.y_rad_s().to_bits(), y.to_bits());
            prop_assert_eq!(sample.z_rad_s().to_bits(), z.to_bits());
            prop_assert_eq!(sample.elapsed_since_activation_us(), elapsed_us);
        }
    }

    #[test]
    fn angular_rate_sample_rejects_any_non_finite_axis(
        a in finite_rate(),
        b in finite_rate(),
        bad in non_finite_rate(),
        axis in 0usize..3usize,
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
    fn angular_rate_sample_negation_preserves_finiteness_and_inverts_axes(
        x in finite_rate(),
        y in finite_rate(),
        z in finite_rate(),
        elapsed_us in any::<u64>(),
    ) {
        let pos = AngularRateSample::new(x, y, z, elapsed_us);
        let neg = AngularRateSample::new(-x, -y, -z, elapsed_us);
        prop_assert!(pos.is_ok());
        prop_assert!(neg.is_ok());
        if let (Ok(p), Ok(n)) = (pos, neg) {
            prop_assert_eq!(p.x_rad_s(), -n.x_rad_s());
            prop_assert_eq!(p.y_rad_s(), -n.y_rad_s());
            prop_assert_eq!(p.z_rad_s(), -n.z_rad_s());
            prop_assert_eq!(p.elapsed_since_activation_us(), n.elapsed_since_activation_us());
        }
    }

    #[test]
    fn angular_rate_sample_copy_preserves_equality_and_error_display_non_empty(
        x in finite_rate(),
        y in finite_rate(),
        z in finite_rate(),
        elapsed_us in any::<u64>(),
    ) {
        if let Ok(sample) = AngularRateSample::new(x, y, z, elapsed_us) {
            let copied = sample;
            prop_assert_eq!(sample, copied);
            prop_assert!(!format!("{sample:?}").is_empty(), "formatted sample should be non-empty");
        }
        let err = AngularRateSampleError::NonFiniteRate;
        prop_assert!(!format!("{err}").is_empty(), "formatted error should be non-empty");
        prop_assert!(!format!("{err:?}").is_empty(), "formatted error should be non-empty");
    }
}
