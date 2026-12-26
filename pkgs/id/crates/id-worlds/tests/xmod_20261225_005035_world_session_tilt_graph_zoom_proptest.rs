//! Property-based invariants for `world_session::tilt` and
//! `world_session::graph_zoom` (audited run `20261225-005035`, `Refs #20785`).

use id_worlds::world_session::graph_zoom::{
    GraphZoomModel, MAX_GRAPH_SCALE, MIN_GRAPH_SCALE, ZoomGesture, ZoomInput,
};
use id_worlds::world_session::{AngularRateSample, AngularRateSampleError};
use proptest::prelude::*;

fn arb_coord() -> impl Strategy<Value = f64> {
    prop_oneof![
        -10_000.0_f64..10_000.0_f64,
        Just(0.0_f64),
        Just(f64::NAN),
        Just(f64::INFINITY),
        Just(f64::NEG_INFINITY),
    ]
}

fn arb_zoom_input() -> impl Strategy<Value = ZoomInput> {
    prop_oneof![
        (0_u64..5_u64, arb_coord(), arb_coord()).prop_map(|(pointer_id, x, y)| ZoomInput::Down {
            pointer_id,
            x,
            y
        }),
        (0_u64..5_u64, arb_coord(), arb_coord()).prop_map(|(pointer_id, x, y)| ZoomInput::Move {
            pointer_id,
            x,
            y
        }),
        (0_u64..5_u64).prop_map(|pointer_id| ZoomInput::Up { pointer_id }),
        Just(ZoomInput::Cancel),
    ]
}

fn arb_non_finite() -> impl Strategy<Value = f64> {
    prop_oneof![Just(f64::NAN), Just(f64::INFINITY), Just(f64::NEG_INFINITY),]
}

proptest! {
    /// `AngularRateSample::new` accepts any finite triple and preserves all
    /// four fields bit-for-bit.
    #[test]
    fn angular_rate_sample_accepts_finite_values(
        x in -1_000.0_f64..1_000.0_f64,
        y in -1_000.0_f64..1_000.0_f64,
        z in -1_000.0_f64..1_000.0_f64,
        elapsed_us in any::<u64>(),
    ) {
        let sample = AngularRateSample::new(x, y, z, elapsed_us)
            .map_err(|e| TestCaseError::fail(format!("expected Ok for finite sample, got {e}")))?;
        prop_assert_eq!(sample.x_rad_s().to_bits(), x.to_bits());
        prop_assert_eq!(sample.y_rad_s().to_bits(), y.to_bits());
        prop_assert_eq!(sample.z_rad_s().to_bits(), z.to_bits());
        prop_assert_eq!(sample.elapsed_since_activation_us(), elapsed_us);
    }

    /// `AngularRateSample::new` rejects any sample where any axis is `NaN`,
    /// `+inf`, or `-inf` with `AngularRateSampleError::NonFiniteRate`.
    #[test]
    fn angular_rate_sample_rejects_any_non_finite_axis(
        finite_a in -100.0_f64..100.0_f64,
        finite_b in -100.0_f64..100.0_f64,
        bad in arb_non_finite(),
        axis in 0_u8..3_u8,
        elapsed_us in any::<u64>(),
    ) {
        let (x, y, z) = match axis {
            0 => (bad, finite_a, finite_b),
            1 => (finite_a, bad, finite_b),
            _ => (finite_a, finite_b, bad),
        };
        let res = AngularRateSample::new(x, y, z, elapsed_us);
        prop_assert_eq!(res, Err(AngularRateSampleError::NonFiniteRate));
    }

    /// Across arbitrary multi-touch input sequences (including `NaN` and
    /// infinite coordinates), `GraphZoomModel` always preserves finite
    /// offsets, finite scale clamped to `[MIN_GRAPH_SCALE, MAX_GRAPH_SCALE]`,
    /// and canonical pointer ordering in `ZoomGesture::Pinch`.
    #[test]
    fn graph_zoom_transform_stays_finite_and_clamped(
        inputs in prop::collection::vec(arb_zoom_input(), 0..80),
    ) {
        let mut model = GraphZoomModel::default();
        for input in inputs {
            let snap = model.handle(input);
            prop_assert!(snap.transform.offset_x.is_finite());
            prop_assert!(snap.transform.offset_y.is_finite());
            prop_assert!(snap.transform.scale.is_finite());
            prop_assert!(snap.transform.scale >= MIN_GRAPH_SCALE);
            prop_assert!(snap.transform.scale <= MAX_GRAPH_SCALE);
            if let ZoomGesture::Pinch {
                first_pointer_id,
                second_pointer_id,
            } = snap.gesture
            {
                prop_assert!(first_pointer_id < second_pointer_id);
            }
        }

        let after_cancel = model.handle(ZoomInput::Cancel);
        prop_assert_eq!(after_cancel.gesture, ZoomGesture::Idle);
        prop_assert!(after_cancel.transform.scale >= MIN_GRAPH_SCALE);
        prop_assert!(after_cancel.transform.scale <= MAX_GRAPH_SCALE);
    }

    /// Adding a third contact during an active pinch transitions to
    /// `ZoomGesture::Cancelled`, freezes the viewport transform until all
    /// three contacts lift, and returns cleanly to `ZoomGesture::Idle`.
    #[test]
    fn graph_zoom_three_finger_cancels_until_all_contacts_lift(
        id_a in 0_u64..100_u64,
        step_b in 1_u64..100_u64,
        step_c in 1_u64..100_u64,
        move_x in -500.0_f64..500.0_f64,
        move_y in -500.0_f64..500.0_f64,
    ) {
        let id_b = id_a.saturating_add(step_b);
        let id_c = id_b.saturating_add(step_c);
        let mut model = GraphZoomModel::default();

        let s1 = model.handle(ZoomInput::Down {
            pointer_id: id_b,
            x: 0.0,
            y: 0.0,
        });
        prop_assert_eq!(s1.gesture, ZoomGesture::Single { pointer_id: id_b });

        let s2 = model.handle(ZoomInput::Down {
            pointer_id: id_a,
            x: 100.0,
            y: 0.0,
        });
        prop_assert_eq!(
            s2.gesture,
            ZoomGesture::Pinch {
                first_pointer_id: id_a,
                second_pointer_id: id_b,
            }
        );

        let s3 = model.handle(ZoomInput::Down {
            pointer_id: id_c,
            x: 50.0,
            y: 50.0,
        });
        prop_assert_eq!(s3.gesture, ZoomGesture::Cancelled);
        let frozen_transform = s3.transform;

        let after_move = model.handle(ZoomInput::Move {
            pointer_id: id_a,
            x: move_x,
            y: move_y,
        });
        prop_assert_eq!(after_move.gesture, ZoomGesture::Cancelled);
        prop_assert_eq!(after_move.transform, frozen_transform);

        prop_assert_eq!(
            model.handle(ZoomInput::Up { pointer_id: id_a }).gesture,
            ZoomGesture::Cancelled
        );
        prop_assert_eq!(
            model.handle(ZoomInput::Up { pointer_id: id_b }).gesture,
            ZoomGesture::Cancelled
        );
        let final_snap = model.handle(ZoomInput::Up { pointer_id: id_c });
        prop_assert_eq!(final_snap.gesture, ZoomGesture::Idle);
        prop_assert_eq!(final_snap.transform, frozen_transform);
    }

    /// During an unclamped two-finger pinch, the world-space focal point under
    /// the baseline centroid remains mapped to the updated centroid.
    #[test]
    fn graph_zoom_pinch_preserves_focal_point(
        cx in -500.0_f64..500.0_f64,
        cy in -500.0_f64..500.0_f64,
        half_span in 20.0_f64..200.0_f64,
        factor in 0.6_f64..3.5_f64,
        shift_x in -200.0_f64..200.0_f64,
        shift_y in -200.0_f64..200.0_f64,
    ) {
        let mut model = GraphZoomModel::default();
        let _ = model.handle(ZoomInput::Down {
            pointer_id: 1,
            x: cx - half_span,
            y: cy,
        });
        let base_snap = model.handle(ZoomInput::Down {
            pointer_id: 2,
            x: cx + half_span,
            y: cy,
        });
        let new_cx = cx + shift_x;
        let new_cy = cy + shift_y;
        let new_half = half_span * factor;

        let _ = model.handle(ZoomInput::Move {
            pointer_id: 1,
            x: new_cx - new_half,
            y: new_cy,
        });
        let moved = model.handle(ZoomInput::Move {
            pointer_id: 2,
            x: new_cx + new_half,
            y: new_cy,
        });

        let expected_scale = factor.clamp(MIN_GRAPH_SCALE, MAX_GRAPH_SCALE);
        prop_assert!((moved.transform.scale - expected_scale).abs() < 1e-6);

        // World point under baseline centroid (initial transform is identity).
        let world_x = (cx - base_snap.transform.offset_x) / base_snap.transform.scale;
        let world_y = (cy - base_snap.transform.offset_y) / base_snap.transform.scale;
        let mapped_x = world_x * moved.transform.scale + moved.transform.offset_x;
        let mapped_y = world_y * moved.transform.scale + moved.transform.offset_y;
        prop_assert!((mapped_x - new_cx).abs() < 1e-5);
        prop_assert!((mapped_y - new_cy).abs() < 1e-5);
    }

    /// Non-finite coordinates on `Down` or `Move` are strict no-ops that leave
    /// both gesture state and viewport transform unchanged.
    #[test]
    fn graph_zoom_ignores_non_finite_coordinates(
        bad in arb_non_finite(),
        good in -500.0_f64..500.0_f64,
    ) {
        let mut model = GraphZoomModel::default();
        let start = model.handle(ZoomInput::Down {
            pointer_id: 1,
            x: good,
            y: good,
        });
        let s1 = model.handle(ZoomInput::Down {
            pointer_id: 2,
            x: bad,
            y: good,
        });
        let s2 = model.handle(ZoomInput::Move {
            pointer_id: 1,
            x: good,
            y: bad,
        });
        prop_assert_eq!(s1, start);
        prop_assert_eq!(s2, start);
    }
}
