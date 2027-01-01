//! Property-based audit tests for `id_worlds::world_session::tilt`
//! (Run 153956, Refs #20785).
//!
//! Exercises public, ungated APIs re-exported through `id_worlds::world_session`:
//! 1. IEEE-754 signed-zero bit preservation (`to_bits`) alongside `PartialEq`
//!    equivalence (`+0.0 == -0.0`).
//! 2. Subnormal finite `f64` bit-exact preservation across all three axes and
//!    `u64` activation timestamp boundaries.
//! 3. Rejection of arbitrary NaN bit patterns (quiet, signaling, negative NaN)
//!    on any axis with `AngularRateSampleError::NonFiniteRate`.
//! 4. `Copy`, `Clone`, `Debug`, `Display`, and `std::error::Error` trait
//!    contracts.

use std::error::Error;

use id_worlds::world_session::{AngularRateSample, AngularRateSampleError};
use proptest::prelude::*;

fn boundary_u64() -> impl Strategy<Value = u64> {
    prop_oneof![
        Just(0_u64),
        Just(1_u64),
        Just(u64::MAX - 1),
        Just(u64::MAX),
        any::<u64>(),
    ]
}

fn subnormal_f64() -> impl Strategy<Value = f64> {
    (any::<bool>(), 1_u64..(1_u64 << 52)).prop_map(|(neg, mantissa)| {
        let sign = if neg { 1_u64 << 63 } else { 0_u64 };
        f64::from_bits(sign | mantissa)
    })
}

fn nan_f64() -> impl Strategy<Value = f64> {
    (any::<bool>(), 1_u64..(1_u64 << 52)).prop_map(|(neg, mantissa)| {
        let sign = if neg { 1_u64 << 63 } else { 0_u64 };
        let exp = 0x7ff_u64 << 52;
        f64::from_bits(sign | exp | mantissa)
    })
}

proptest! {
    #[test]
    fn signed_zero_preserves_sign_bit_and_compares_equal(
        elapsed_us in boundary_u64(),
    ) {
        let Ok(pos) = AngularRateSample::new(0.0, 0.0, 0.0, elapsed_us) else {
            return Err(TestCaseError::fail("positive zero sample rejected"));
        };
        let Ok(neg) = AngularRateSample::new(-0.0, -0.0, -0.0, elapsed_us) else {
            return Err(TestCaseError::fail("negative zero sample rejected"));
        };

        prop_assert_eq!(pos.x_rad_s().to_bits(), 0.0_f64.to_bits());
        prop_assert_eq!(neg.x_rad_s().to_bits(), (-0.0_f64).to_bits());
        prop_assert_eq!(neg.y_rad_s().to_bits(), (-0.0_f64).to_bits());
        prop_assert_eq!(neg.z_rad_s().to_bits(), (-0.0_f64).to_bits());
        prop_assert_ne!(pos.x_rad_s().to_bits(), neg.x_rad_s().to_bits());
        prop_assert_eq!(pos, neg);
        prop_assert_eq!(pos.elapsed_since_activation_us(), elapsed_us);
    }

    #[test]
    fn subnormal_rates_round_trip_bit_for_bit(
        x in subnormal_f64(),
        y in subnormal_f64(),
        z in subnormal_f64(),
        elapsed_us in boundary_u64(),
    ) {
        let Ok(sample) = AngularRateSample::new(x, y, z, elapsed_us) else {
            return Err(TestCaseError::fail("subnormal finite rate rejected"));
        };
        prop_assert!(sample.x_rad_s().is_subnormal());
        prop_assert!(sample.y_rad_s().is_subnormal());
        prop_assert!(sample.z_rad_s().is_subnormal());
        prop_assert_eq!(sample.x_rad_s().to_bits(), x.to_bits());
        prop_assert_eq!(sample.y_rad_s().to_bits(), y.to_bits());
        prop_assert_eq!(sample.z_rad_s().to_bits(), z.to_bits());
        prop_assert_eq!(sample.elapsed_since_activation_us(), elapsed_us);

        let copied = sample;
        let cloned = sample.clone();
        prop_assert_eq!(copied, sample);
        prop_assert_eq!(cloned, sample);
    }

    #[test]
    fn arbitrary_nan_payloads_are_rejected_on_every_axis(
        nan in nan_f64(),
        a in subnormal_f64(),
        b in subnormal_f64(),
        axis in 0_usize..3_usize,
        elapsed_us in boundary_u64(),
    ) {
        let (x, y, z) = match axis {
            0 => (nan, a, b),
            1 => (a, nan, b),
            _ => (a, b, nan),
        };
        prop_assert_eq!(
            AngularRateSample::new(x, y, z, elapsed_us),
            Err(AngularRateSampleError::NonFiniteRate)
        );
    }
}

#[test]
fn debug_display_and_error_traits_are_well_formed() -> Result<(), String> {
    let sample = AngularRateSample::new(0.25, -0.5, 1.0, 99)
        .map_err(|e| format!("unexpected refusal: {e}"))?;
    let dbg_sample = format!("{sample:?}");
    assert!(dbg_sample.contains("AngularRateSample"));

    let err = AngularRateSampleError::NonFiniteRate;
    assert_eq!(
        err.to_string(),
        "angular rate sample contains a non-finite axis"
    );
    assert!(format!("{err:?}").contains("NonFiniteRate"));
    assert!(err.source().is_none());
    Ok(())
}
