//! Property-based edge-case tests for [`id_worlds::world_session::graph_zoom`].

use id_worlds::world_session::graph_zoom::{
    GraphZoomModel, MAX_GRAPH_SCALE, MIN_GRAPH_SCALE, ViewportTransform, ZoomGesture, ZoomInput,
};
use proptest::prelude::*;

fn coord_strategy() -> impl Strategy<Value = f64> {
    -2_000.0f64..2_000.0f64
}

fn non_finite_strategy() -> impl Strategy<Value = f64> {
    prop_oneof![
        Just(f64::NAN),
        Just(f64::INFINITY),
        Just(f64::NEG_INFINITY),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn non_finite_down_and_move_inputs_are_ignored_without_mutating_state(
        p1 in 1u64..1_000u64,
        x in coord_strategy(),
        y in coord_strategy(),
        bad in non_finite_strategy(),
    ) {
        let mut model = GraphZoomModel::default();
        let s0 = model.handle(ZoomInput::Down {
            pointer_id: p1,
            x: bad,
            y,
        });
        prop_assert_eq!(s0.gesture, ZoomGesture::Idle);
        prop_assert_eq!(s0.transform, ViewportTransform::default());

        let s1 = model.handle(ZoomInput::Down {
            pointer_id: p1,
            x,
            y,
        });
        prop_assert_eq!(s1.gesture, ZoomGesture::Single { pointer_id: p1 });

        let s2 = model.handle(ZoomInput::Move {
            pointer_id: p1,
            x,
            y: bad,
        });
        prop_assert_eq!(s2.gesture, ZoomGesture::Single { pointer_id: p1 });
        prop_assert!(s2.transform.scale.is_finite());
        prop_assert!(s2.transform.offset_x.is_finite());
        prop_assert!(s2.transform.offset_y.is_finite());
    }

    #[test]
    fn pinch_scale_remains_finite_and_clamped_within_bounds(
        p_low in 1u64..500u64,
        p_delta in 1u64..500u64,
        x1 in -500.0f64..500.0f64,
        y1 in -500.0f64..500.0f64,
        dx in 10.0f64..300.0f64,
        dy in -200.0f64..200.0f64,
        mx2 in -1_500.0f64..1_500.0f64,
        my2 in -1_500.0f64..1_500.0f64,
    ) {
        let p_high = p_low.saturating_add(p_delta);
        let mut model = GraphZoomModel::default();

        let s1 = model.handle(ZoomInput::Down {
            pointer_id: p_high,
            x: x1,
            y: y1,
        });
        prop_assert_eq!(s1.gesture, ZoomGesture::Single { pointer_id: p_high });

        let s2 = model.handle(ZoomInput::Down {
            pointer_id: p_low,
            x: x1 + dx,
            y: y1 + dy,
        });
        prop_assert_eq!(
            s2.gesture,
            ZoomGesture::Pinch {
                first_pointer_id: p_low,
                second_pointer_id: p_high,
            }
        );

        let s3 = model.handle(ZoomInput::Move {
            pointer_id: p_low,
            x: mx2,
            y: my2,
        });
        prop_assert!(s3.transform.scale.is_finite());
        prop_assert!(s3.transform.scale >= MIN_GRAPH_SCALE);
        prop_assert!(s3.transform.scale <= MAX_GRAPH_SCALE);
        prop_assert!(s3.transform.offset_x.is_finite());
        prop_assert!(s3.transform.offset_y.is_finite());
    }

    #[test]
    fn third_contact_cancels_until_all_contacts_lift(
        p1 in 1u64..100u64,
        p2 in 101u64..200u64,
        p3 in 201u64..300u64,
        x in -300.0f64..300.0f64,
        y in -300.0f64..300.0f64,
    ) {
        let mut model = GraphZoomModel::default();
        model.handle(ZoomInput::Down { pointer_id: p1, x, y });
        model.handle(ZoomInput::Down {
            pointer_id: p2,
            x: x + 40.0,
            y: y + 40.0,
        });
        let cancelled = model.handle(ZoomInput::Down {
            pointer_id: p3,
            x: x + 80.0,
            y: y + 80.0,
        });
        prop_assert_eq!(cancelled.gesture, ZoomGesture::Cancelled);

        let after_one_up = model.handle(ZoomInput::Up { pointer_id: p3 });
        prop_assert_eq!(after_one_up.gesture, ZoomGesture::Cancelled);

        let after_two_up = model.handle(ZoomInput::Up { pointer_id: p2 });
        prop_assert_eq!(after_two_up.gesture, ZoomGesture::Cancelled);

        let after_all_up = model.handle(ZoomInput::Up { pointer_id: p1 });
        prop_assert_eq!(after_all_up.gesture, ZoomGesture::Idle);
    }

    #[test]
    fn duplicate_pointer_down_cancels_and_explicit_cancel_resets_to_idle(
        p1 in 1u64..1_000u64,
        x in coord_strategy(),
        y in coord_strategy(),
    ) {
        let mut model = GraphZoomModel::default();
        model.handle(ZoomInput::Down { pointer_id: p1, x, y });
        let dup = model.handle(ZoomInput::Down {
            pointer_id: p1,
            x: x + 1.0,
            y: y + 1.0,
        });
        prop_assert_eq!(dup.gesture, ZoomGesture::Cancelled);

        let reset = model.handle(ZoomInput::Cancel);
        prop_assert_eq!(reset.gesture, ZoomGesture::Idle);
    }

    #[test]
    fn lifting_one_pinch_pointer_transitions_to_single_with_remaining_pointer(
        p1 in 1u64..500u64,
        p2 in 501u64..1_000u64,
        x in -200.0f64..200.0f64,
        y in -200.0f64..200.0f64,
        lift_first in any::<bool>(),
    ) {
        let mut model = GraphZoomModel::default();
        model.handle(ZoomInput::Down { pointer_id: p1, x, y });
        model.handle(ZoomInput::Down {
            pointer_id: p2,
            x: x + 50.0,
            y: y + 50.0,
        });

        let (lifted, remaining) = if lift_first { (p1, p2) } else { (p2, p1) };
        let after_lift = model.handle(ZoomInput::Up { pointer_id: lifted });
        prop_assert_eq!(after_lift.gesture, ZoomGesture::Single { pointer_id: remaining });

        let after_last = model.handle(ZoomInput::Up { pointer_id: remaining });
        prop_assert_eq!(after_last.gesture, ZoomGesture::Idle);
    }
}
