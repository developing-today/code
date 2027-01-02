//! Property-based invariants for `id_worlds::world_session::graph_zoom`.
//!
//! Covers scale bounds (`[MIN_GRAPH_SCALE, MAX_GRAPH_SCALE]`), transform finiteness
//! under arbitrary and non-finite inputs, focal-point preservation during pinch zoom,
//! multi-contact / duplicate-pointer cancellation until all contacts lift, and
//! explicit `ZoomInput::Cancel` reset semantics.

use id_worlds::world_session::graph_zoom::{
    GraphZoomModel, MAX_GRAPH_SCALE, MIN_GRAPH_SCALE, ViewportTransform, ZoomGesture, ZoomInput,
};
use proptest::prelude::*;

fn arb_coord() -> impl Strategy<Value = f64> {
    prop_oneof![
        8 => -2000.0_f64..2000.0_f64,
        1 => Just(f64::NAN),
        1 => prop_oneof![Just(f64::INFINITY), Just(f64::NEG_INFINITY)],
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

#[test]
fn graph_zoom_constants_and_defaults() {
    assert!((MIN_GRAPH_SCALE - 0.5).abs() < f64::EPSILON);
    assert!((MAX_GRAPH_SCALE - 4.0).abs() < f64::EPSILON);
    let def = ViewportTransform::default();
    assert!((def.offset_x - 0.0).abs() < f64::EPSILON);
    assert!((def.offset_y - 0.0).abs() < f64::EPSILON);
    assert!((def.scale - 1.0).abs() < f64::EPSILON);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Across any arbitrary sequence of pointer inputs (including NaN and infinities),
    /// the viewport transform remains finite and `scale` stays within
    /// `[MIN_GRAPH_SCALE, MAX_GRAPH_SCALE]`.
    #[test]
    fn arbitrary_inputs_preserve_finiteness_and_scale_bounds(
        inputs in prop::collection::vec(arb_input(), 0..64),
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

    /// Non-finite `Down` or `Move` coordinates are strict no-ops that leave both
    /// gesture state and viewport transform unchanged.
    #[test]
    fn non_finite_coordinates_are_noops(
        pointer_id in 0_u64..10_u64,
        good_x in -500.0_f64..500.0_f64,
        good_y in -500.0_f64..500.0_f64,
        bad_val in prop_oneof![Just(f64::NAN), Just(f64::INFINITY), Just(f64::NEG_INFINITY)],
    ) {
        let mut model = GraphZoomModel::default();
        let before = model.handle(ZoomInput::Down {
            pointer_id,
            x: good_x,
            y: good_y,
        });

        let after_down = model.handle(ZoomInput::Down {
            pointer_id: pointer_id.saturating_add(1),
            x: bad_val,
            y: good_y,
        });
        prop_assert_eq!(after_down, before);

        let after_move = model.handle(ZoomInput::Move {
            pointer_id,
            x: good_x,
            y: bad_val,
        });
        prop_assert_eq!(after_move, before);
    }

    /// Symmetric pinch scaling around a stationary focal point `(cx, cy)` keeps the
    /// focal point fixed in world coordinates and clamps scale to
    /// `[MIN_GRAPH_SCALE, MAX_GRAPH_SCALE]`.
    #[test]
    fn symmetric_pinch_preserves_focal_point(
        cx in -500.0_f64..500.0_f64,
        cy in -500.0_f64..500.0_f64,
        base_half in 10.0_f64..100.0_f64,
        factor in 0.2_f64..6.0_f64,
    ) {
        let mut model = GraphZoomModel::default();
        let s1 = model.handle(ZoomInput::Down {
            pointer_id: 1,
            x: cx - base_half,
            y: cy,
        });
        prop_assert_eq!(s1.gesture, ZoomGesture::Single { pointer_id: 1 });

        let s2 = model.handle(ZoomInput::Down {
            pointer_id: 2,
            x: cx + base_half,
            y: cy,
        });
        prop_assert_eq!(
            s2.gesture,
            ZoomGesture::Pinch {
                first_pointer_id: 1,
                second_pointer_id: 2,
            }
        );

        let new_half = base_half * factor;
        let _ = model.handle(ZoomInput::Move {
            pointer_id: 1,
            x: cx - new_half,
            y: cy,
        });
        let s3 = model.handle(ZoomInput::Move {
            pointer_id: 2,
            x: cx + new_half,
            y: cy,
        });

        let expected_scale = factor.clamp(MIN_GRAPH_SCALE, MAX_GRAPH_SCALE);
        prop_assert!((s3.transform.scale - expected_scale).abs() < 1e-9);

        // World point under `(cx, cy)` must match original `(cx, cy)` (default offset 0, scale 1).
        let world_x = (cx - s3.transform.offset_x) / s3.transform.scale;
        let world_y = (cy - s3.transform.offset_y) / s3.transform.scale;
        prop_assert!((world_x - cx).abs() < 1e-6);
        prop_assert!((world_y - cy).abs() < 1e-6);
    }

    /// Introducing a third contact cancels the gesture and freezes the transform until
    /// all three contacts lift, then returns to `ZoomGesture::Idle`.
    #[test]
    fn third_contact_cancels_until_all_contacts_lift(
        x1 in -300.0_f64..300.0_f64,
        y1 in -300.0_f64..300.0_f64,
        dx in 20.0_f64..150.0_f64,
        move_x in -300.0_f64..300.0_f64,
    ) {
        let mut model = GraphZoomModel::default();
        let _ = model.handle(ZoomInput::Down {
            pointer_id: 1,
            x: x1,
            y: y1,
        });
        let _ = model.handle(ZoomInput::Down {
            pointer_id: 2,
            x: x1 + dx,
            y: y1,
        });
        let cancelled = model.handle(ZoomInput::Down {
            pointer_id: 3,
            x: x1,
            y: y1 + dx,
        });
        prop_assert_eq!(cancelled.gesture, ZoomGesture::Cancelled);
        let frozen_transform = cancelled.transform;

        // Moves while cancelled must not alter the transform.
        let moved = model.handle(ZoomInput::Move {
            pointer_id: 1,
            x: move_x,
            y: y1,
        });
        prop_assert_eq!(moved.gesture, ZoomGesture::Cancelled);
        prop_assert_eq!(moved.transform, frozen_transform);

        // Lifting 1 and 2 still leaves contact 3 active -> still Cancelled.
        let up1 = model.handle(ZoomInput::Up { pointer_id: 1 });
        prop_assert_eq!(up1.gesture, ZoomGesture::Cancelled);
        let up2 = model.handle(ZoomInput::Up { pointer_id: 2 });
        prop_assert_eq!(up2.gesture, ZoomGesture::Cancelled);

        // Lifting the final contact returns to Idle while keeping the transform.
        let up3 = model.handle(ZoomInput::Up { pointer_id: 3 });
        prop_assert_eq!(up3.gesture, ZoomGesture::Idle);
        prop_assert_eq!(up3.transform, frozen_transform);
    }

    /// `ZoomInput::Cancel` resets any active gesture to `Idle` while preserving the
    /// accumulated `ViewportTransform`.
    #[test]
    fn explicit_cancel_resets_gesture_and_preserves_transform(
        inputs in prop::collection::vec(arb_input(), 1..24),
    ) {
        let mut model = GraphZoomModel::default();
        let mut last = ZoomGesture::Idle;
        let mut last_transform = ViewportTransform::default();
        for input in inputs {
            let snap = model.handle(input);
            last = snap.gesture;
            last_transform = snap.transform;
        }
        let _ = last;
        let after_cancel = model.handle(ZoomInput::Cancel);
        prop_assert_eq!(after_cancel.gesture, ZoomGesture::Idle);
        prop_assert_eq!(after_cancel.transform, last_transform);
    }
}
