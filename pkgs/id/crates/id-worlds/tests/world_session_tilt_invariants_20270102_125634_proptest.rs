//! Property-based invariant tests for `id_worlds::world_session::tilt` (Wave 225, Refs #20785).

use std::error::Error as _;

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
    fn finite_axes_and_timestamps_roundtrip_exactly_including_subnormals(
        x in finite_rate(),
        y in finite_rate(),
        z in finite_rate(),
        elapsed_us in any::<u64>(),
    ) {
        let Ok(sample) = AngularRateSample::new(x, y, z, elapsed_us) else {
            prop_assert!(false, "finite angular rates must construct cleanly");
            return Ok(());
        };
        let copied = sample;
        prop_assert_eq!(copied, sample);
        prop_assert_eq!(sample.x_rad_s().to_bits(), x.to_bits());
        prop_assert_eq!(sample.y_rad_s().to_bits(), y.to_bits());
        prop_assert_eq!(sample.z_rad_s().to_bits(), z.to_bits());
        prop_assert_eq!(sample.elapsed_since_activation_us(), elapsed_us);
        prop_assert!(!format!("{sample:?}").is_empty());
    }

    #[test]
    fn non_finite_rate_on_any_axis_subset_is_rejected(
        fx in finite_rate(),
        fy in finite_rate(),
        fz in finite_rate(),
        bx in non_finite_rate(),
        by in non_finite_rate(),
        bz in non_finite_rate(),
        mask in 1u8..=7u8,
        elapsed_us in any::<u64>(),
    ) {
        let x = if (mask & 1) != 0 { bx } else { fx };
        let y = if (mask & 2) != 0 { by } else { fy };
        let z = if (mask & 4) != 0 { bz } else { fz };

        prop_assert_eq!(
            AngularRateSample::new(x, y, z, elapsed_us),
            Err(AngularRateSampleError::NonFiniteRate)
        );
    }

    #[test]
    fn signed_zero_equivalence_and_timestamp_sensitivity(
        elapsed_us in any::<u64>(),
        other_elapsed_us in any::<u64>(),
        x in finite_rate(),
        y in finite_rate(),
        z in finite_rate(),
    ) {
        let Ok(pos_zero) = AngularRateSample::new(0.0, -0.0, 0.0, elapsed_us) else {
            prop_assert!(false, "signed zeros are finite");
            return Ok(());
        };
        let Ok(neg_zero) = AngularRateSample::new(-0.0, 0.0, -0.0, elapsed_us) else {
            prop_assert!(false, "signed zeros are finite");
            return Ok(());
        };
        prop_assert_eq!(pos_zero, neg_zero);

        let Ok(s1) = AngularRateSample::new(x, y, z, elapsed_us) else {
            prop_assert!(false, "finite sample s1");
            return Ok(());
        };
        let Ok(s2) = AngularRateSample::new(x, y, z, other_elapsed_us) else {
            prop_assert!(false, "finite sample s2");
            return Ok(());
        };
        prop_assert_eq!(s1 == s2, elapsed_us == other_elapsed_us);
    }

    #[test]
    fn error_contract_preserves_display_debug_and_no_source(
        elapsed_us in any::<u64>(),
    ) {
        let err = AngularRateSample::new(f64::NAN, 0.0, 0.0, elapsed_us);
        let Err(inner) = err else {
            prop_assert!(false, "NaN must produce Err");
            return Ok(());
        };
        let copy = inner;
        prop_assert_eq!(inner, copy);
        prop_assert_eq!(inner, AngularRateSampleError::NonFiniteRate);
        prop_assert!(!inner.to_string().is_empty());
        prop_assert!(!format!("{inner:?}").is_empty());
        prop_assert!(inner.source().is_none());
    }
}
