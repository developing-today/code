//! Property-based audit tests for `id_worlds::world_session::AngularRateSample`.
//!
//! Producer run: `20261228-022840` (`Gemini`, generic runtime name only).
//! Verifies finite-rate acceptance, bit-exact accessor round-trips, non-finite
//! rejection across all axes, signed-zero equality, and `Display`/`Debug` safety.

use id_worlds::world_session::{AngularRateSample, AngularRateSampleError};
use proptest::prelude::*;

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
    /// Any triple of finite `f64` angular rates and any `u64` activation-relative
    /// microsecond timestamp constructs an `AngularRateSample` preserving exact
    /// IEEE-754 bit patterns and reflexive equality.
    #[test]
    fn prop_angular_rate_sample_finite_roundtrip(
        x in finite_f64(),
        y in finite_f64(),
        z in finite_f64(),
        elapsed_us in any::<u64>(),
    ) {
        let Ok(sample) = AngularRateSample::new(x, y, z, elapsed_us) else {
            return Err(TestCaseError::fail("finite angular rate sample was rejected"));
        };
        prop_assert_eq!(sample.x_rad_s().to_bits(), x.to_bits());
        prop_assert_eq!(sample.y_rad_s().to_bits(), y.to_bits());
        prop_assert_eq!(sample.z_rad_s().to_bits(), z.to_bits());
        prop_assert_eq!(sample.elapsed_since_activation_us(), elapsed_us);
        prop_assert_eq!(sample, sample);
        prop_assert!(!format!("{sample:?}").is_empty(), "expected the asserted condition to hold");
    }

    /// Supplying `NaN`, `+inf`, or `-inf` on any axis (X, Y, or Z) always fails
    /// closed with `AngularRateSampleError::NonFiniteRate`.
    #[test]
    fn prop_angular_rate_sample_rejects_non_finite_axis(
        bad in non_finite_f64(),
        good_a in finite_f64(),
        good_b in finite_f64(),
        axis in 0u8..3u8,
        elapsed_us in any::<u64>(),
    ) {
        let (x, y, z) = match axis {
            0 => (bad, good_a, good_b),
            1 => (good_a, bad, good_b),
            _ => (good_a, good_b, bad),
        };
        let res = AngularRateSample::new(x, y, z, elapsed_us);
        prop_assert_eq!(res, Err(AngularRateSampleError::NonFiniteRate));
        if let Err(err) = res {
            prop_assert!(!err.to_string().is_empty());
        }
    }

    /// Positive and negative zero (`+0.0` / `-0.0`) are both accepted as finite
    /// rates and compare equal under `PartialEq` when timestamps match.
    #[test]
    fn prop_angular_rate_sample_signed_zero_equality(elapsed_us in any::<u64>()) {
        let Ok(pos) = AngularRateSample::new(0.0, 0.0, 0.0, elapsed_us) else {
            return Err(TestCaseError::fail("+0.0 sample rejected"));
        };
        let Ok(neg) = AngularRateSample::new(-0.0, -0.0, -0.0, elapsed_us) else {
            return Err(TestCaseError::fail("-0.0 sample rejected"));
        };
        prop_assert_eq!(pos, neg);
    }
}
