//! Property-based integration audit tests for `id_worlds::world_session::graph_zoom`
//! (`pkgs/id/crates/id-worlds/src/world_session/graph_zoom.rs`).
//!
//! Covers finite/clamped transform safety under arbitrary pointer streams (including
//! NaN/Inf and extreme coordinates), unclamped focal-point preservation, 3-finger /
//! duplicate-pointer cancellation latching, coincident-contact baseline deferral,
//! and canonical pointer-ID ordering.
//!
//! Refs #20785.

#![allow(missing_docs)]

use id_worlds::world_session::graph_zoom::{
    GraphZoomModel, MAX_GRAPH_SCALE, MIN_GRAPH_SCALE, ViewportTransform, ZoomGesture, ZoomInput,
};
use proptest::prelude::*;

fn arb_coord() -> impl Strategy<Value = f64> {
    prop_oneof![
        -10_000.0_f64..=10_000.0_f64,
        Just(0.0_f64),
        Just(-0.0_f64),
        Just(1.0e150_f64),
        Just(-1.0e150_f64),
        Just(f64::NAN),
        Just(f64::INFINITY),
        Just(f64::NEG_INFINITY),
    ]
}

fn arb_input() -> impl Strategy<Value = ZoomInput> {
    prop_oneof![
        (0_u64..5_u64, arb_coord(), arb_coord()).prop_map(|(pointer_id, x, y)| ZoomInput::Down {
            pointer_id,
            x,
            y,
        }),
        (0_u64..5_u64, arb_coord(), arb_coord()).prop_map(|(pointer_id, x, y)| ZoomInput::Move {
            pointer_id,
            x,
            y,
        }),
        (0_u64..5_u64).prop_map(|pointer_id| ZoomInput::Up { pointer_id }),
        Just(ZoomInput::Cancel),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn arbitrary_input_stream_never_produces_non_finite_or_out_of_bounds_transform(
        inputs in prop::collection::vec(arb_input(), 1..64),
    ) {
        let mut model = GraphZoomModel::default();
        for input in inputs {
            let snap = model.handle(input);
            prop_assert!(snap.transform.offset_x.is_finite());
            prop_assert!(snap.transform.offset_y.is_finite());
            prop_assert!(snap.transform.scale.is_finite());
            prop_assert!(snap.transform.scale >= MIN_GRAPH_SCALE);
            prop_assert!(snap.transform.scale <= MAX_GRAPH_SCALE);
        }
    }

    #[test]
    fn unclamped_pinch_preserves_world_focal_point_and_monotonic_scale(
        cx0 in -500.0_f64..=500.0_f64,
        cy0 in -500.0_f64..=500.0_f64,
        half_d0 in 10.0_f64..=200.0_f64,
        cx1 in -500.0_f64..=500.0_f64,
        cy1 in -500.0_f64..=500.0_f64,
        scale_factor in 0.55_f64..=3.8_f64,
    ) {
        let mut model = GraphZoomModel::default();
        let _ = model.handle(ZoomInput::Down {
            pointer_id: 1,
            x: cx0 - half_d0,
            y: cy0,
        });
        let start = model.handle(ZoomInput::Down {
            pointer_id: 2,
            x: cx0 + half_d0,
            y: cy0,
        });
        prop_assert_eq!(start.transform, ViewportTransform::default());
        prop_assert_eq!(
            start.gesture,
            ZoomGesture::Pinch {
                first_pointer_id: 1,
                second_pointer_id: 2,
            }
        );

        let half_d1 = half_d0 * scale_factor;
        let _ = model.handle(ZoomInput::Move {
            pointer_id: 1,
            x: cx1 - half_d1,
            y: cy1,
        });
        let moved = model.handle(ZoomInput::Move {
            pointer_id: 2,
            x: cx1 + half_d1,
            y: cy1,
        });

        let expected_scale = scale_factor.clamp(MIN_GRAPH_SCALE, MAX_GRAPH_SCALE);
        prop_assert!((moved.transform.scale - expected_scale).abs() <= 1.0e-9);

        // World-space focal point under centroid must be invariant:
        // (cx1 - offset_x) / scale == (cx0 - 0.0) / 1.0
        let world_x = (cx1 - moved.transform.offset_x) / moved.transform.scale;
        let world_y = (cy1 - moved.transform.offset_y) / moved.transform.scale;
        prop_assert!((world_x - cx0).abs() <= 1.0e-6);
        prop_assert!((world_y - cy0).abs() <= 1.0e-6);
    }

    #[test]
    fn three_finger_or_duplicate_down_cancels_until_all_contacts_lift(
        x0 in -200.0_f64..=200.0_f64,
        y0 in -200.0_f64..=200.0_f64,
        dx in 10.0_f64..=100.0_f64,
        move_x in -200.0_f64..=200.0_f64,
        move_y in -200.0_f64..=200.0_f64,
    ) {
        let mut model = GraphZoomModel::default();
        let _ = model.handle(ZoomInput::Down {
            pointer_id: 10,
            x: x0,
            y: y0,
        });
        let _ = model.handle(ZoomInput::Down {
            pointer_id: 20,
            x: x0 + dx,
            y: y0,
        });
        let cancelled = model.handle(ZoomInput::Down {
            pointer_id: 30,
            x: x0,
            y: y0 + dx,
        });
        prop_assert_eq!(cancelled.gesture, ZoomGesture::Cancelled);
        let frozen = cancelled.transform;

        // Moves while cancelled must not alter transform or leave Cancelled.
        let after_move = model.handle(ZoomInput::Move {
            pointer_id: 10,
            x: move_x,
            y: move_y,
        });
        prop_assert_eq!(after_move.gesture, ZoomGesture::Cancelled);
        prop_assert_eq!(after_move.transform, frozen);

        // Lifting 1 and 2 contacts still stays Cancelled; lifting the 3rd returns Idle.
        let up1 = model.handle(ZoomInput::Up { pointer_id: 10 });
        prop_assert_eq!(up1.gesture, ZoomGesture::Cancelled);
        let up2 = model.handle(ZoomInput::Up { pointer_id: 20 });
        prop_assert_eq!(up2.gesture, ZoomGesture::Cancelled);
        let up3 = model.handle(ZoomInput::Up { pointer_id: 30 });
        prop_assert_eq!(up3.gesture, ZoomGesture::Idle);
        prop_assert_eq!(up3.transform, frozen);
    }

    #[test]
    fn coincident_two_finger_down_defers_baseline_without_nan(
        x in -300.0_f64..=300.0_f64,
        y in -300.0_f64..=300.0_f64,
        sep in 5.0_f64..=100.0_f64,
    ) {
        let mut model = GraphZoomModel::default();
        let _ = model.handle(ZoomInput::Down {
            pointer_id: 1,
            x,
            y,
        });
        let same_spot = model.handle(ZoomInput::Down {
            pointer_id: 2,
            x,
            y,
        });
        prop_assert_eq!(
            same_spot.gesture,
            ZoomGesture::Pinch {
                first_pointer_id: 1,
                second_pointer_id: 2,
            }
        );
        prop_assert_eq!(same_spot.transform, ViewportTransform::default());

        // First separating move establishes the baseline without jumping scale.
        let baseline_snap = model.handle(ZoomInput::Move {
            pointer_id: 2,
            x: x + sep,
            y,
        });
        prop_assert_eq!(baseline_snap.transform, ViewportTransform::default());

        // Doubling the separation now scales to 2.0.
        let doubled = model.handle(ZoomInput::Move {
            pointer_id: 2,
            x: x + 2.0 * sep,
            y,
        });
        prop_assert!((doubled.transform.scale - 2.0).abs() <= 1.0e-9);
    }

    #[test]
    fn pinch_pointer_ids_are_ordered_regardless_of_down_order(
        a in 0_u64..1000_u64,
        b in 0_u64..1000_u64,
    ) {
        prop_assume!(a != b);
        let mut model = GraphZoomModel::default();
        let _ = model.handle(ZoomInput::Down {
            pointer_id: a,
            x: 0.0,
            y: 0.0,
        });
        let snap = model.handle(ZoomInput::Down {
            pointer_id: b,
            x: 10.0,
            y: 0.0,
        });
        prop_assert_eq!(
            snap.gesture,
            ZoomGesture::Pinch {
                first_pointer_id: a.min(b),
                second_pointer_id: a.max(b),
            }
        );
    }
}
