//! Property-based integration tests for `id_worlds::world_session::graph_zoom`
//! covering finite clamped scale bounds under arbitrary pointer sequences,
//! explicit cancel behavior, ordered two-finger pinch transitions, and
//! three-contact cancellation recovery.

use id_worlds::world_session::graph_zoom::{
    GraphZoomModel, MAX_GRAPH_SCALE, MIN_GRAPH_SCALE, ZoomGesture, ZoomInput,
};
use proptest::prelude::*;

fn coord_strategy() -> impl Strategy<Value = f64> {
    prop_oneof![
        8 => -2_000.0f64..=2_000.0f64,
        1 => Just(f64::NAN),
        1 => Just(f64::INFINITY),
    ]
}

fn finite_coord_strategy() -> impl Strategy<Value = f64> {
    -1_000.0f64..=1_000.0f64
}

fn zoom_input_strategy() -> impl Strategy<Value = ZoomInput> {
    prop_oneof![
        4 => (0u64..5u64, coord_strategy(), coord_strategy())
            .prop_map(|(pointer_id, x, y)| ZoomInput::Down { pointer_id, x, y }),
        6 => (0u64..5u64, coord_strategy(), coord_strategy())
            .prop_map(|(pointer_id, x, y)| ZoomInput::Move { pointer_id, x, y }),
        4 => (0u64..5u64).prop_map(|pointer_id| ZoomInput::Up { pointer_id }),
        1 => Just(ZoomInput::Cancel),
    ]
}

proptest! {
    #[test]
    fn prop_arbitrary_sequence_preserves_finite_clamped_scale_and_offsets(
        inputs in prop::collection::vec(zoom_input_strategy(), 1..48),
    ) {
        let mut model = GraphZoomModel::default();
        for input in inputs {
            let snap = model.handle(input);
            prop_assert!(snap.transform.scale.is_finite());
            prop_assert!(snap.transform.scale >= MIN_GRAPH_SCALE);
            prop_assert!(snap.transform.scale <= MAX_GRAPH_SCALE);
            prop_assert!(snap.transform.offset_x.is_finite());
            prop_assert!(snap.transform.offset_y.is_finite());
        }
    }

    #[test]
    fn prop_explicit_cancel_returns_idle_and_preserves_transform(
        inputs in prop::collection::vec(zoom_input_strategy(), 0..24),
    ) {
        let mut model = GraphZoomModel::default();
        let mut last = model.handle(ZoomInput::Cancel);
        for input in inputs {
            last = model.handle(input);
        }
        let cancelled = model.handle(ZoomInput::Cancel);
        prop_assert_eq!(cancelled.gesture, ZoomGesture::Idle);
        prop_assert_eq!(cancelled.transform, last.transform);
    }

    #[test]
    fn prop_two_finger_pinch_orders_ids_and_lifts_to_single_then_idle(
        p1 in 0u64..100u64,
        p2 in 0u64..100u64,
        x1 in finite_coord_strategy(),
        y1 in finite_coord_strategy(),
        dx in 10.0f64..300.0f64,
        dy in 10.0f64..300.0f64,
    ) {
        prop_assume!(p1 != p2);
        let mut model = GraphZoomModel::default();
        let s1 = model.handle(ZoomInput::Down {
            pointer_id: p1,
            x: x1,
            y: y1,
        });
        prop_assert_eq!(s1.gesture, ZoomGesture::Single { pointer_id: p1 });

        let s2 = model.handle(ZoomInput::Down {
            pointer_id: p2,
            x: x1 + dx,
            y: y1 + dy,
        });
        prop_assert_eq!(
            s2.gesture,
            ZoomGesture::Pinch {
                first_pointer_id: p1.min(p2),
                second_pointer_id: p1.max(p2),
            }
        );

        let moved = model.handle(ZoomInput::Move {
            pointer_id: p2,
            x: x1 + dx * 2.0,
            y: y1 + dy * 2.0,
        });
        prop_assert!(moved.transform.scale >= MIN_GRAPH_SCALE);
        prop_assert!(moved.transform.scale <= MAX_GRAPH_SCALE);

        let lift1 = model.handle(ZoomInput::Up { pointer_id: p1 });
        prop_assert_eq!(lift1.gesture, ZoomGesture::Single { pointer_id: p2 });

        let lift2 = model.handle(ZoomInput::Up { pointer_id: p2 });
        prop_assert_eq!(lift2.gesture, ZoomGesture::Idle);
    }

    #[test]
    fn prop_third_contact_cancels_until_all_contacts_lift(
        p1 in 0u64..50u64,
        p2 in 50u64..100u64,
        p3 in 100u64..150u64,
        x in finite_coord_strategy(),
        y in finite_coord_strategy(),
    ) {
        let mut model = GraphZoomModel::default();
        let _ = model.handle(ZoomInput::Down { pointer_id: p1, x, y });
        let _ = model.handle(ZoomInput::Down {
            pointer_id: p2,
            x: x + 20.0,
            y,
        });
        let s3 = model.handle(ZoomInput::Down {
            pointer_id: p3,
            x: x + 40.0,
            y,
        });
        prop_assert_eq!(s3.gesture, ZoomGesture::Cancelled);

        let u1 = model.handle(ZoomInput::Up { pointer_id: p1 });
        prop_assert_eq!(u1.gesture, ZoomGesture::Cancelled);

        let u2 = model.handle(ZoomInput::Up { pointer_id: p2 });
        prop_assert_eq!(u2.gesture, ZoomGesture::Cancelled);

        let u3 = model.handle(ZoomInput::Up { pointer_id: p3 });
        prop_assert_eq!(u3.gesture, ZoomGesture::Idle);
    }
}
