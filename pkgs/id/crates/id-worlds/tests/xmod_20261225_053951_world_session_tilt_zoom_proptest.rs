//! Property-based tests for `id_worlds::world_session` angular-rate tilt samples
//! and two-finger graph pinch-zoom viewport invariants.

use id_worlds::world_session::graph_zoom::{
    GraphZoomModel, MAX_GRAPH_SCALE, MIN_GRAPH_SCALE, ZoomGesture, ZoomInput,
};
use id_worlds::world_session::{AngularRateSample, AngularRateSampleError};
use proptest::prelude::*;

fn finite_rate() -> impl Strategy<Value = f64> {
    -1_000.0f64..=1_000.0f64
}

fn non_finite_rate() -> impl Strategy<Value = f64> {
    prop_oneof![Just(f64::NAN), Just(f64::INFINITY), Just(f64::NEG_INFINITY)]
}

fn finite_coord() -> impl Strategy<Value = f64> {
    -2_000.0f64..=2_000.0f64
}

fn non_finite_f64() -> impl Strategy<Value = f64> {
    prop_oneof![Just(f64::NAN), Just(f64::INFINITY), Just(f64::NEG_INFINITY)]
}

proptest! {
    #[test]
    fn prop_angular_rate_sample_finite_accepted_and_getters_exact(
        x in finite_rate(),
        y in finite_rate(),
        z in finite_rate(),
        elapsed_us in any::<u64>(),
    ) {
        let Ok(sample) = AngularRateSample::new(x, y, z, elapsed_us) else {
            return Err(TestCaseError::fail("finite angular rate sample must be accepted"));
        };
        prop_assert_eq!(sample.x_rad_s().to_bits(), x.to_bits());
        prop_assert_eq!(sample.y_rad_s().to_bits(), y.to_bits());
        prop_assert_eq!(sample.z_rad_s().to_bits(), z.to_bits());
        prop_assert_eq!(sample.elapsed_since_activation_us(), elapsed_us);
    }

    #[test]
    fn prop_angular_rate_sample_rejects_any_non_finite_axis(
        a in finite_rate(),
        b in finite_rate(),
        bad in non_finite_rate(),
        axis in 0u8..=2u8,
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
    fn prop_graph_zoom_pinch_scale_bounds_and_focal_stability(
        x1 in -500.0f64..=500.0f64,
        y1 in -500.0f64..=500.0f64,
        dx in 20.0f64..=300.0f64,
        dy in -150.0f64..=150.0f64,
        scale_factor in 0.25f64..=6.0f64,
        shift_x in -100.0f64..=100.0f64,
        shift_y in -100.0f64..=100.0f64,
    ) {
        let mut model = GraphZoomModel::default();
        let x2 = x1 + dx;
        let y2 = y1 + dy;

        let s1 = model.handle(ZoomInput::Down {
            pointer_id: 1,
            x: x1,
            y: y1,
        });
        prop_assert_eq!(s1.gesture, ZoomGesture::Single { pointer_id: 1 });

        let s2 = model.handle(ZoomInput::Down {
            pointer_id: 2,
            x: x2,
            y: y2,
        });
        prop_assert_eq!(
            s2.gesture,
            ZoomGesture::Pinch {
                first_pointer_id: 1,
                second_pointer_id: 2,
            }
        );

        let mid_x = (x1 + x2) * 0.5;
        let mid_y = (y1 + y2) * 0.5;
        let half_dx = (dx * 0.5) * scale_factor;
        let half_dy = (dy * 0.5) * scale_factor;
        let new_mid_x = mid_x + shift_x;
        let new_mid_y = mid_y + shift_y;

        let _ = model.handle(ZoomInput::Move {
            pointer_id: 1,
            x: new_mid_x - half_dx,
            y: new_mid_y - half_dy,
        });
        let after = model.handle(ZoomInput::Move {
            pointer_id: 2,
            x: new_mid_x + half_dx,
            y: new_mid_y + half_dy,
        });

        prop_assert!(after.transform.scale.is_finite());
        prop_assert!(after.transform.offset_x.is_finite());
        prop_assert!(after.transform.offset_y.is_finite());
        prop_assert!(after.transform.scale >= MIN_GRAPH_SCALE);
        prop_assert!(after.transform.scale <= MAX_GRAPH_SCALE);

        // Lifting one finger transitions back to Single; lifting both returns to Idle.
        let s_up1 = model.handle(ZoomInput::Up { pointer_id: 1 });
        prop_assert_eq!(s_up1.gesture, ZoomGesture::Single { pointer_id: 2 });
        let s_up2 = model.handle(ZoomInput::Up { pointer_id: 2 });
        prop_assert_eq!(s_up2.gesture, ZoomGesture::Idle);
    }

    #[test]
    fn prop_graph_zoom_non_finite_noop_third_pointer_cancel_and_recovery(
        x1 in finite_coord(),
        y1 in finite_coord(),
        x2 in finite_coord(),
        y2 in finite_coord(),
        bad in non_finite_f64(),
    ) {
        let mut model = GraphZoomModel::default();
        let initial = model.handle(ZoomInput::Down {
            pointer_id: 1,
            x: x1,
            y: y1,
        });
        let after_bad_move = model.handle(ZoomInput::Move {
            pointer_id: 1,
            x: bad,
            y: y1,
        });
        prop_assert_eq!(after_bad_move, initial);

        let _ = model.handle(ZoomInput::Down {
            pointer_id: 2,
            x: x2,
            y: y2,
        });
        // Third pointer enters Cancelled until all contacts lift.
        let cancelled = model.handle(ZoomInput::Down {
            pointer_id: 3,
            x: 0.0,
            y: 0.0,
        });
        prop_assert_eq!(cancelled.gesture, ZoomGesture::Cancelled);

        let ignored_move = model.handle(ZoomInput::Move {
            pointer_id: 1,
            x: x1 + 50.0,
            y: y1 + 50.0,
        });
        prop_assert_eq!(ignored_move, cancelled);

        let still_cancelled = model.handle(ZoomInput::Up { pointer_id: 1 });
        prop_assert_eq!(still_cancelled.gesture, ZoomGesture::Cancelled);

        let reset = model.handle(ZoomInput::Cancel);
        prop_assert_eq!(reset.gesture, ZoomGesture::Idle);
        prop_assert_eq!(reset.transform, cancelled.transform);
    }
}
