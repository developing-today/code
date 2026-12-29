//! Property-based tests for `id_worlds::world_session::graph_zoom`
//! multi-touch state transitions, focal-point-preserving pinch transforms,
//! scale clamping, cancellation, and non-finite input resilience.

use id_worlds::world_session::graph_zoom::{
    GraphZoomModel, MAX_GRAPH_SCALE, MIN_GRAPH_SCALE, ViewportTransform, ZoomGesture, ZoomInput,
};
use proptest::prelude::*;

fn finite_coord() -> impl Strategy<Value = f64> {
    -10_000.0f64..10_000.0f64
}

fn non_finite_f64() -> impl Strategy<Value = f64> {
    prop_oneof![Just(f64::NAN), Just(f64::INFINITY), Just(f64::NEG_INFINITY)]
}

fn arbitrary_coord() -> impl Strategy<Value = f64> {
    prop_oneof![
        8 => finite_coord(),
        1 => non_finite_f64(),
    ]
}

fn zoom_input_strategy() -> impl Strategy<Value = ZoomInput> {
    prop_oneof![
        4 => (0u64..6, arbitrary_coord(), arbitrary_coord())
            .prop_map(|(pointer_id, x, y)| ZoomInput::Down { pointer_id, x, y }),
        6 => (0u64..6, arbitrary_coord(), arbitrary_coord())
            .prop_map(|(pointer_id, x, y)| ZoomInput::Move { pointer_id, x, y }),
        4 => (0u64..6).prop_map(|pointer_id| ZoomInput::Up { pointer_id }),
        1 => Just(ZoomInput::Cancel),
    ]
}

fn assert_valid_transform(transform: ViewportTransform) -> Result<(), TestCaseError> {
    prop_assert!(transform.scale.is_finite());
    prop_assert!(transform.offset_x.is_finite());
    prop_assert!(transform.offset_y.is_finite());
    prop_assert!(transform.scale >= MIN_GRAPH_SCALE);
    prop_assert!(transform.scale <= MAX_GRAPH_SCALE);
    Ok(())
}

proptest! {
    #[test]
    fn arbitrary_input_stream_preserves_finite_clamped_transform_and_ordered_pinch_ids(
        inputs in prop::collection::vec(zoom_input_strategy(), 1..80),
    ) {
        let mut model = GraphZoomModel::default();
        for input in inputs {
            let snap = model.handle(input);
            assert_valid_transform(snap.transform)?;
            if let ZoomGesture::Pinch {
                first_pointer_id,
                second_pointer_id,
            } = snap.gesture
            {
                prop_assert!(first_pointer_id < second_pointer_id);
            }
        }
    }

    #[test]
    fn pinch_preserves_focal_point_for_unclamped_scaling_and_translation(
        p1 in 0u64..100,
        p2_delta in 1u64..100,
        cx in -2_000.0f64..2_000.0f64,
        cy in -2_000.0f64..2_000.0f64,
        half_dx in 20.0f64..500.0f64,
        half_dy in -500.0f64..500.0f64,
        tx in -1_000.0f64..1_000.0f64,
        ty in -1_000.0f64..1_000.0f64,
        scale_factor in 0.55f64..3.5f64,
    ) {
        let p2 = p1.saturating_add(p2_delta);
        let mut model = GraphZoomModel::default();

        let x1 = cx - half_dx;
        let y1 = cy - half_dy;
        let x2 = cx + half_dx;
        let y2 = cy + half_dy;

        let s1 = model.handle(ZoomInput::Down {
            pointer_id: p2,
            x: x2,
            y: y2,
        });
        prop_assert_eq!(s1.gesture, ZoomGesture::Single { pointer_id: p2 });

        let s2 = model.handle(ZoomInput::Down {
            pointer_id: p1,
            x: x1,
            y: y1,
        });
        prop_assert_eq!(
            s2.gesture,
            ZoomGesture::Pinch {
                first_pointer_id: p1,
                second_pointer_id: p2,
            }
        );

        let new_cx = cx + tx;
        let new_cy = cy + ty;
        let new_x1 = new_cx - half_dx * scale_factor;
        let new_y1 = new_cy - half_dy * scale_factor;
        let new_x2 = new_cx + half_dx * scale_factor;
        let new_y2 = new_cy + half_dy * scale_factor;

        let _ = model.handle(ZoomInput::Move {
            pointer_id: p1,
            x: new_x1,
            y: new_y1,
        });
        let final_snap = model.handle(ZoomInput::Move {
            pointer_id: p2,
            x: new_x2,
            y: new_y2,
        });

        assert_valid_transform(final_snap.transform)?;
        prop_assert!((final_snap.transform.scale - scale_factor).abs() < 1e-6);

        let mapped_x = final_snap.transform.offset_x + final_snap.transform.scale * cx;
        let mapped_y = final_snap.transform.offset_y + final_snap.transform.scale * cy;
        prop_assert!((mapped_x - new_cx).abs() < 1e-5);
        prop_assert!((mapped_y - new_cy).abs() < 1e-5);
    }

    #[test]
    fn third_or_duplicate_contact_cancels_until_all_contacts_lift_and_freezes_transform(
        x1 in finite_coord(),
        y1 in finite_coord(),
        x2 in finite_coord(),
        y2 in finite_coord(),
        x3 in finite_coord(),
        y3 in finite_coord(),
        use_duplicate in any::<bool>(),
    ) {
        let mut model = GraphZoomModel::default();
        let _ = model.handle(ZoomInput::Down {
            pointer_id: 1,
            x: x1,
            y: y1,
        });
        let before_cancel = model.handle(ZoomInput::Down {
            pointer_id: 2,
            x: x2,
            y: y2,
        });

        let trigger_id = if use_duplicate { 1 } else { 3 };
        let cancelled = model.handle(ZoomInput::Down {
            pointer_id: trigger_id,
            x: x3,
            y: y3,
        });
        prop_assert_eq!(cancelled.gesture, ZoomGesture::Cancelled);
        prop_assert_eq!(cancelled.transform, before_cancel.transform);

        let moved = model.handle(ZoomInput::Move {
            pointer_id: 1,
            x: x3,
            y: y3,
        });
        prop_assert_eq!(moved.gesture, ZoomGesture::Cancelled);
        prop_assert_eq!(moved.transform, before_cancel.transform);

        let after_up_1 = model.handle(ZoomInput::Up { pointer_id: 1 });
        prop_assert_eq!(after_up_1.gesture, ZoomGesture::Cancelled);

        if !use_duplicate {
            let after_up_2 = model.handle(ZoomInput::Up { pointer_id: 2 });
            prop_assert_eq!(after_up_2.gesture, ZoomGesture::Cancelled);
            let after_up_3 = model.handle(ZoomInput::Up { pointer_id: 3 });
            prop_assert_eq!(after_up_3.gesture, ZoomGesture::Idle);
            prop_assert_eq!(after_up_3.transform, before_cancel.transform);
        } else {
            let after_up_2 = model.handle(ZoomInput::Up { pointer_id: 2 });
            prop_assert_eq!(after_up_2.gesture, ZoomGesture::Idle);
            prop_assert_eq!(after_up_2.transform, before_cancel.transform);
        }
    }

    #[test]
    fn non_finite_inputs_are_ignored_without_mutating_snapshot(
        x1 in finite_coord(),
        y1 in finite_coord(),
        x2 in finite_coord(),
        y2 in finite_coord(),
        bad in non_finite_f64(),
    ) {
        let mut model = GraphZoomModel::default();
        let _ = model.handle(ZoomInput::Down {
            pointer_id: 10,
            x: x1,
            y: y1,
        });
        let baseline = model.handle(ZoomInput::Down {
            pointer_id: 20,
            x: x2,
            y: y2,
        });

        for bad_input in [
            ZoomInput::Down {
                pointer_id: 30,
                x: bad,
                y: y1,
            },
            ZoomInput::Down {
                pointer_id: 30,
                x: x1,
                y: bad,
            },
            ZoomInput::Move {
                pointer_id: 10,
                x: bad,
                y: y2,
            },
            ZoomInput::Move {
                pointer_id: 20,
                x: x2,
                y: bad,
            },
        ] {
            let snap = model.handle(bad_input);
            prop_assert_eq!(snap, baseline);
        }
    }

    #[test]
    fn lift_and_cancel_transitions_return_to_expected_gesture_preserving_transform(
        p1 in 0u64..50,
        p2_delta in 1u64..50,
        x1 in -1_000.0f64..1_000.0f64,
        y1 in -1_000.0f64..1_000.0f64,
        x2 in -1_000.0f64..1_000.0f64,
        y2 in -1_000.0f64..1_000.0f64,
        lift_first in any::<bool>(),
    ) {
        let p2 = p1.saturating_add(p2_delta);
        let mut model = GraphZoomModel::default();
        let _ = model.handle(ZoomInput::Down {
            pointer_id: p1,
            x: x1,
            y: y1,
        });
        let pinch_snap = model.handle(ZoomInput::Down {
            pointer_id: p2,
            x: x2,
            y: y2,
        });

        let (lifted, remaining) = if lift_first { (p1, p2) } else { (p2, p1) };
        let after_one_up = model.handle(ZoomInput::Up { pointer_id: lifted });
        prop_assert_eq!(
            after_one_up.gesture,
            ZoomGesture::Single {
                pointer_id: remaining
            }
        );
        prop_assert_eq!(after_one_up.transform, pinch_snap.transform);

        let after_cancel = model.handle(ZoomInput::Cancel);
        prop_assert_eq!(after_cancel.gesture, ZoomGesture::Idle);
        prop_assert_eq!(after_cancel.transform, pinch_snap.transform);

        let restarted = model.handle(ZoomInput::Down {
            pointer_id: p1,
            x: x1,
            y: y1,
        });
        prop_assert_eq!(restarted.gesture, ZoomGesture::Single { pointer_id: p1 });
    }
}
