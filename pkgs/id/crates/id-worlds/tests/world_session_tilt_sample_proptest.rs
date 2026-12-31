//! Property-based tests for `id_worlds::world_session::AngularRateSample` finite-axis validation and accessors.
//!
//! ABI.md Boundary Note (2026-12-31, Run 213):
//! - Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//!   `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
//!   and `pkgs/id/examples/roc-stdio/platform.roc`.
//! - Pure Rust property-test suite for `AngularRateSample`; declares no FFI exports,
//!   host shims, or Roc platform bindings (zero ABI drift).
//! - Refs #20792, Refs #20785.

use id_worlds::world_session::{AngularRateSample, AngularRateSampleError};
use proptest::prelude::*;

fn arb_finite_rate() -> impl Strategy<Value = f64> {
    prop::num::f64::NORMAL | prop::num::f64::SUBNORMAL | prop::num::f64::ZERO
}

fn arb_non_finite() -> impl Strategy<Value = f64> {
    prop_oneof![Just(f64::NAN), Just(f64::INFINITY), Just(f64::NEG_INFINITY)]
}

proptest! {
    #[test]
    fn finite_axes_construct_and_preserve_exact_values(
        x in arb_finite_rate(),
        y in arb_finite_rate(),
        z in arb_finite_rate(),
        elapsed_us in any::<u64>(),
    ) {
        let sample = AngularRateSample::new(x, y, z, elapsed_us);
        prop_assert!(sample.is_ok());
        if let Ok(s) = sample {
            prop_assert_eq!(s.x_rad_s().to_bits(), x.to_bits());
            prop_assert_eq!(s.y_rad_s().to_bits(), y.to_bits());
            prop_assert_eq!(s.z_rad_s().to_bits(), z.to_bits());
            prop_assert_eq!(s.elapsed_since_activation_us(), elapsed_us);
            prop_assert_eq!(s, s);
        }
    }

    #[test]
    fn any_non_finite_axis_is_rejected_with_non_finite_rate(
        a in arb_finite_rate(),
        b in arb_finite_rate(),
        bad in arb_non_finite(),
        axis in 0_u8..3_u8,
        elapsed_us in any::<u64>(),
    ) {
        let (x, y, z) = match axis {
            0 => (bad, a, b),
            1 => (a, bad, b),
            _ => (a, b, bad),
        };
        let err = AngularRateSample::new(x, y, z, elapsed_us);
        prop_assert_eq!(err, Err(AngularRateSampleError::NonFiniteRate));
        prop_assert!(!AngularRateSampleError::NonFiniteRate.to_string().is_empty());
    }

    #[test]
    fn signed_zero_and_equality_semantics(elapsed_us in any::<u64>()) {
        let neg_zero = AngularRateSample::new(-0.0, 0.0, -0.0, elapsed_us);
        let pos_zero = AngularRateSample::new(0.0, -0.0, 0.0, elapsed_us);
        prop_assert!(neg_zero.is_ok());
        prop_assert!(pos_zero.is_ok());
        if let (Ok(a), Ok(b)) = (neg_zero, pos_zero) {
            prop_assert_eq!(a, b);
            let copied = a;
            prop_assert_eq!(copied, b);
            let debug_a = format!("{a:?}");
            prop_assert!(!debug_a.is_empty());
        }
    }

    #[test]
    fn distinct_timestamps_produce_unequal_samples(
        x in -100.0_f64..100.0_f64,
        y in -100.0_f64..100.0_f64,
        z in -100.0_f64..100.0_f64,
        t1 in any::<u64>(),
        delta in 1_u64..10_000,
    ) {
        let t2 = t1.wrapping_add(delta);
        if t1 != t2 {
            let s1 = AngularRateSample::new(x, y, z, t1);
            let s2 = AngularRateSample::new(x, y, z, t2);
            if let (Ok(a), Ok(b)) = (s1, s2) {
                prop_assert_ne!(a, b);
            }
        }
    }
}
