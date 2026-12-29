//! Deep property-based invariants for `id_worlds::world_session::graph_zoom`
//! (local pinch-to-zoom viewport transform state machine).
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/world_session/graph_zoom.rs`
//! Run: `20261227-152847` (`Gemini`, `Refs #20785`).

use id_worlds::world_session::graph_zoom::{
    GraphZoomModel, MAX_GRAPH_SCALE, MIN_GRAPH_SCALE, ZoomGesture, ZoomInput,
};
use proptest::prelude::*;

fn coord_strategy() -> impl Strategy<Value = f64> {
    prop_oneof![
        8 => -10_000.0_f64..=10_000.0_f64,
        1 => Just(f64::NAN),
        1 => Just(f64::INFINITY),
        1 => Just(f64::NEG_INFINITY),
    ]
}

fn input_strategy() -> impl Strategy<Value = ZoomInput> {
    prop_oneof![
        4 => (0_u64..=5_u64, coord_strategy(), coord_strategy()).prop_map(|(pointer_id, x, y)| ZoomInput::Down { pointer_id, x, y }),
        6 => (0_u64..=5_u64, coord_strategy(), coord_strategy()).prop_map(|(pointer_id, x, y)| ZoomInput::Move { pointer_id, x, y }),
        4 => (0_u64..=5_u64).prop_map(|pointer_id| ZoomInput::Up { pointer_id }),
        1 => Just(ZoomInput::Cancel),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn prop_arbitrary_input_sequence_preserves_finite_clamped_transform(
        inputs in prop::collection::vec(input_strategy(), 1..80),
        probe_pointer in 10_u64..=50_u64,
        probe_x in -500.0_f64..=500.0_f64,
        probe_y in -500.0_f64..=500.0_f64,
    ) {
        let mut model = GraphZoomModel::default();
        let mut last_snapshot = model.handle(ZoomInput::Cancel);
        prop_assert_eq!(last_snapshot.gesture, ZoomGesture::Idle);

        for input in inputs {
            let snap = model.handle(input);
            prop_assert!(snap.transform.scale.is_finite());
            prop_assert!(snap.transform.offset_x.is_finite());
            prop_assert!(snap.transform.offset_y.is_finite());
            prop_assert!(snap.transform.scale >= MIN_GRAPH_SCALE);
            prop_assert!(snap.transform.scale <= MAX_GRAPH_SCALE);
            if let ZoomGesture::Pinch { first_pointer_id, second_pointer_id } = snap.gesture {
                prop_assert!(first_pointer_id < second_pointer_id);
            }
            last_snapshot = snap;
        }

        // Explicit Cancel always returns to Idle while preserving the transform.
        let cancelled = model.handle(ZoomInput::Cancel);
        prop_assert_eq!(cancelled.gesture, ZoomGesture::Idle);
        prop_assert_eq!(cancelled.transform, last_snapshot.transform);

        // Fresh Down after Cancel enters Single cleanly.
        let after_down = model.handle(ZoomInput::Down {
            pointer_id: probe_pointer,
            x: probe_x,
            y: probe_y,
        });
        prop_assert_eq!(after_down.gesture, ZoomGesture::Single { pointer_id: probe_pointer });
        prop_assert_eq!(after_down.transform, last_snapshot.transform);
    }

    #[test]
    fn prop_pinch_focal_point_invariance_and_scale_clamping(
        p1 in 0_u64..=100_u64,
        p2_delta in 1_u64..=100_u64,
        cx0 in -1000.0_f64..=1000.0_f64,
        cy0 in -1000.0_f64..=1000.0_f64,
        half_dx in 5.0_f64..=400.0_f64,
        half_dy in -400.0_f64..=400.0_f64,
        zoom_factor in 0.05_f64..=12.0_f64,
        pan_x in -500.0_f64..=500.0_f64,
        pan_y in -500.0_f64..=500.0_f64,
    ) {
        let p2 = p1.saturating_add(p2_delta);
        let mut model = GraphZoomModel::default();

        // Put pointers down in reverse order to also verify canonical ordering.
        let s1 = model.handle(ZoomInput::Down {
            pointer_id: p2,
            x: cx0 + half_dx,
            y: cy0 + half_dy,
        });
        prop_assert_eq!(s1.gesture, ZoomGesture::Single { pointer_id: p2 });

        let s2 = model.handle(ZoomInput::Down {
            pointer_id: p1,
            x: cx0 - half_dx,
            y: cy0 - half_dy,
        });
        prop_assert_eq!(
            s2.gesture,
            ZoomGesture::Pinch {
                first_pointer_id: p1,
                second_pointer_id: p2,
            }
        );

        let cx1 = cx0 + pan_x;
        let cy1 = cy0 + pan_y;
        let _ = model.handle(ZoomInput::Move {
            pointer_id: p1,
            x: cx1 - half_dx * zoom_factor,
            y: cy1 - half_dy * zoom_factor,
        });
        let moved = model.handle(ZoomInput::Move {
            pointer_id: p2,
            x: cx1 + half_dx * zoom_factor,
            y: cy1 + half_dy * zoom_factor,
        });

        let expected_scale = zoom_factor.clamp(MIN_GRAPH_SCALE, MAX_GRAPH_SCALE);
        prop_assert!((moved.transform.scale - expected_scale).abs() < 1e-6);

        // Focal-point invariance: the world point under baseline centroid (cx0, cy0)
        // maps to the new centroid (cx1, cy1) after the transform update.
        let world_x = (cx0 - s2.transform.offset_x) / s2.transform.scale;
        let world_y = (cy0 - s2.transform.offset_y) / s2.transform.scale;
        let mapped_x = world_x * moved.transform.scale + moved.transform.offset_x;
        let mapped_y = world_y * moved.transform.scale + moved.transform.offset_y;
        prop_assert!((mapped_x - cx1).abs() < 1e-5);
        prop_assert!((mapped_y - cy1).abs() < 1e-5);
    }

    #[test]
    fn prop_third_contact_cancels_until_all_contacts_lift(
        x1 in -500.0_f64..=500.0_f64,
        y1 in -500.0_f64..=500.0_f64,
        dx in 10.0_f64..=200.0_f64,
        x3 in -500.0_f64..=500.0_f64,
        y3 in -500.0_f64..=500.0_f64,
    ) {
        let mut model = GraphZoomModel::default();
        let _ = model.handle(ZoomInput::Down { pointer_id: 1, x: x1, y: y1 });
        let pinch = model.handle(ZoomInput::Down { pointer_id: 2, x: x1 + dx, y: y1 });
        prop_assert_eq!(pinch.gesture, ZoomGesture::Pinch { first_pointer_id: 1, second_pointer_id: 2 });

        // Third contact cancels and freezes transform.
        let cancelled = model.handle(ZoomInput::Down { pointer_id: 3, x: x3, y: y3 });
        prop_assert_eq!(cancelled.gesture, ZoomGesture::Cancelled);
        prop_assert_eq!(cancelled.transform, pinch.transform);

        // Moves while cancelled do not change gesture or transform.
        let moved = model.handle(ZoomInput::Move { pointer_id: 1, x: x1 + 99.0, y: y1 - 77.0 });
        prop_assert_eq!(moved.gesture, ZoomGesture::Cancelled);
        prop_assert_eq!(moved.transform, pinch.transform);

        // Lifting 1 and 2 still remains Cancelled because pointer 3 is still down.
        prop_assert_eq!(model.handle(ZoomInput::Up { pointer_id: 1 }).gesture, ZoomGesture::Cancelled);
        prop_assert_eq!(model.handle(ZoomInput::Up { pointer_id: 2 }).gesture, ZoomGesture::Cancelled);

        // Lifting the final contact returns to Idle with frozen transform.
        let idle = model.handle(ZoomInput::Up { pointer_id: 3 });
        prop_assert_eq!(idle.gesture, ZoomGesture::Idle);
        prop_assert_eq!(idle.transform, pinch.transform);
    }

    #[test]
    fn prop_non_finite_coordinates_are_ignored_without_corrupting_state(
        x1 in -300.0_f64..=300.0_f64,
        y1 in -300.0_f64..=300.0_f64,
        dx in 10.0_f64..=150.0_f64,
        bad_val in prop_oneof![Just(f64::NAN), Just(f64::INFINITY), Just(f64::NEG_INFINITY)],
    ) {
        let mut model = GraphZoomModel::default();
        let _ = model.handle(ZoomInput::Down { pointer_id: 1, x: x1, y: y1 });
        let before = model.handle(ZoomInput::Down { pointer_id: 2, x: x1 + dx, y: y1 });

        let after_bad_down = model.handle(ZoomInput::Down { pointer_id: 3, x: bad_val, y: 0.0 });
        prop_assert_eq!(after_bad_down, before);

        let after_bad_move_x = model.handle(ZoomInput::Move { pointer_id: 1, x: bad_val, y: y1 });
        prop_assert_eq!(after_bad_move_x, before);

        let after_bad_move_y = model.handle(ZoomInput::Move { pointer_id: 2, x: x1 + dx, y: bad_val });
        prop_assert_eq!(after_bad_move_y, before);
    }

    #[test]
    fn prop_pinch_to_single_to_idle_lift_transitions(
        p1 in 0_u64..=100_u64,
        p2_delta in 1_u64..=100_u64,
        lift_first in any::<bool>(),
        x in -400.0_f64..=400.0_f64,
        y in -400.0_f64..=400.0_f64,
        dx in 5.0_f64..=200.0_f64,
    ) {
        let p2 = p1.saturating_add(p2_delta);
        let mut model = GraphZoomModel::default();
        let _ = model.handle(ZoomInput::Down { pointer_id: p1, x, y });
        let _ = model.handle(ZoomInput::Down { pointer_id: p2, x: x + dx, y });
        let zoomed = model.handle(ZoomInput::Move { pointer_id: p2, x: x + dx * 1.5, y });

        let (lifted, remaining) = if lift_first { (p1, p2) } else { (p2, p1) };
        let single = model.handle(ZoomInput::Up { pointer_id: lifted });
        prop_assert_eq!(single.gesture, ZoomGesture::Single { pointer_id: remaining });
        prop_assert_eq!(single.transform, zoomed.transform);

        let idle = model.handle(ZoomInput::Up { pointer_id: remaining });
        prop_assert_eq!(idle.gesture, ZoomGesture::Idle);
        prop_assert_eq!(idle.transform, zoomed.transform);
    }
}
