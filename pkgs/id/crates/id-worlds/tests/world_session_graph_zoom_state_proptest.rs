//! Property-based tests for `world_session::graph_zoom` state invariants.

use id_worlds::world_session::graph_zoom::{
    GraphZoomModel, MAX_GRAPH_SCALE, MIN_GRAPH_SCALE, ViewportTransform, ZoomGesture, ZoomInput,
};
use proptest::prelude::*;

#[derive(Debug, Clone)]
enum FiniteOp {
    Down { pointer_id: u64, x: f64, y: f64 },
    Move { pointer_id: u64, x: f64, y: f64 },
    Up { pointer_id: u64 },
    Cancel,
}

impl FiniteOp {
    const fn into_input(self) -> ZoomInput {
        match self {
            Self::Down { pointer_id, x, y } => ZoomInput::Down { pointer_id, x, y },
            Self::Move { pointer_id, x, y } => ZoomInput::Move { pointer_id, x, y },
            Self::Up { pointer_id } => ZoomInput::Up { pointer_id },
            Self::Cancel => ZoomInput::Cancel,
        }
    }
}

fn finite_coord() -> impl Strategy<Value = f64> {
    -10_000.0_f64..=10_000.0_f64
}

fn finite_op() -> impl Strategy<Value = FiniteOp> {
    prop_oneof![
        (0_u64..8, finite_coord(), finite_coord()).prop_map(|(pointer_id, x, y)| FiniteOp::Down {
            pointer_id,
            x,
            y
        }),
        (0_u64..8, finite_coord(), finite_coord()).prop_map(|(pointer_id, x, y)| FiniteOp::Move {
            pointer_id,
            x,
            y
        }),
        (0_u64..8).prop_map(|pointer_id| FiniteOp::Up { pointer_id }),
        Just(FiniteOp::Cancel),
    ]
}

fn non_finite_f64() -> impl Strategy<Value = f64> {
    prop_oneof![Just(f64::NAN), Just(f64::INFINITY), Just(f64::NEG_INFINITY)]
}

fn transform_bits(t: ViewportTransform) -> (u64, u64, u64) {
    (
        t.offset_x.to_bits(),
        t.offset_y.to_bits(),
        t.scale.to_bits(),
    )
}

proptest! {
    #[test]
    fn finite_input_sequences_preserve_clamped_scale_and_finite_transform(
        ops in prop::collection::vec(finite_op(), 1..64)
    ) {
        let mut model = GraphZoomModel::default();
        let mut last_transform = ViewportTransform::default();

        for op in ops {
            let is_cancel = matches!(op, FiniteOp::Cancel);
            let snap = model.handle(op.into_input());

            prop_assert!(snap.transform.offset_x.is_finite());
            prop_assert!(snap.transform.offset_y.is_finite());
            prop_assert!(snap.transform.scale.is_finite());
            prop_assert!(snap.transform.scale >= MIN_GRAPH_SCALE);
            prop_assert!(snap.transform.scale <= MAX_GRAPH_SCALE);

            if is_cancel {
                prop_assert_eq!(snap.gesture, ZoomGesture::Idle);
                prop_assert_eq!(transform_bits(snap.transform), transform_bits(last_transform));
            }
            last_transform = snap.transform;
        }
    }

    #[test]
    fn non_finite_coordinates_never_mutate_gesture_or_transform(
        prefix in prop::collection::vec(finite_op(), 0..24),
        pointer_id in 0_u64..8,
        bad_val in non_finite_f64(),
        good_val in finite_coord(),
        bad_in_x in any::<bool>(),
        is_down in any::<bool>(),
    ) {
        let mut model = GraphZoomModel::default();
        let mut prev_gesture = ZoomGesture::Idle;
        let mut prev_transform = ViewportTransform::default();

        for op in prefix {
            let snap = model.handle(op.into_input());
            prev_gesture = snap.gesture;
            prev_transform = snap.transform;
        }

        let (x, y) = if bad_in_x {
            (bad_val, good_val)
        } else {
            (good_val, bad_val)
        };
        let bad_input = if is_down {
            ZoomInput::Down { pointer_id, x, y }
        } else {
            ZoomInput::Move { pointer_id, x, y }
        };

        let after = model.handle(bad_input);
        prop_assert_eq!(after.gesture, prev_gesture);
        prop_assert_eq!(transform_bits(after.transform), transform_bits(prev_transform));
    }

    #[test]
    fn pinch_orders_pointer_ids_and_downgrades_cleanly_on_lift(
        a in 0_u64..10_000,
        delta in 1_u64..10_000,
        swap in any::<bool>(),
        lift_first in any::<bool>(),
        ax in finite_coord(),
        ay in finite_coord(),
        bx in finite_coord(),
        by in finite_coord(),
    ) {
        let b = a.saturating_add(delta);
        let (first_down, second_down) = if swap { (b, a) } else { (a, b) };
        let mut model = GraphZoomModel::default();

        let s1 = model.handle(ZoomInput::Down {
            pointer_id: first_down,
            x: ax,
            y: ay,
        });
        prop_assert_eq!(s1.gesture, ZoomGesture::Single { pointer_id: first_down });

        let s2 = model.handle(ZoomInput::Down {
            pointer_id: second_down,
            x: bx,
            y: by,
        });
        prop_assert_eq!(
            s2.gesture,
            ZoomGesture::Pinch {
                first_pointer_id: a,
                second_pointer_id: b,
            }
        );

        let (lifted, remaining) = if lift_first { (a, b) } else { (b, a) };
        let s3 = model.handle(ZoomInput::Up { pointer_id: lifted });
        prop_assert_eq!(s3.gesture, ZoomGesture::Single { pointer_id: remaining });

        let s4 = model.handle(ZoomInput::Up {
            pointer_id: remaining,
        });
        prop_assert_eq!(s4.gesture, ZoomGesture::Idle);
    }

    #[test]
    fn duplicate_down_or_third_contact_cancels_until_all_lifted(
        p0 in 0_u64..1_000,
        d1 in 1_u64..1_000,
        d2 in 1_u64..1_000,
        x0 in finite_coord(),
        y0 in finite_coord(),
        x1 in finite_coord(),
        y1 in finite_coord(),
        x2 in finite_coord(),
        y2 in finite_coord(),
        use_duplicate in any::<bool>(),
    ) {
        let p1 = p0.saturating_add(d1);
        let p2 = p1.saturating_add(d2);
        let mut model = GraphZoomModel::default();

        let _ = model.handle(ZoomInput::Down {
            pointer_id: p0,
            x: x0,
            y: y0,
        });

        let cancelled = if use_duplicate {
            model.handle(ZoomInput::Down {
                pointer_id: p0,
                x: x1,
                y: y1,
            })
        } else {
            let _ = model.handle(ZoomInput::Down {
                pointer_id: p1,
                x: x1,
                y: y1,
            });
            model.handle(ZoomInput::Down {
                pointer_id: p2,
                x: x2,
                y: y2,
            })
        };

        prop_assert_eq!(cancelled.gesture, ZoomGesture::Cancelled);
        let frozen_bits = transform_bits(cancelled.transform);

        let moved = model.handle(ZoomInput::Move {
            pointer_id: p0,
            x: x2,
            y: y2,
        });
        prop_assert_eq!(moved.gesture, ZoomGesture::Cancelled);
        prop_assert_eq!(transform_bits(moved.transform), frozen_bits);

        if use_duplicate {
            let after_up = model.handle(ZoomInput::Up { pointer_id: p0 });
            prop_assert_eq!(after_up.gesture, ZoomGesture::Idle);
        } else {
            let u0 = model.handle(ZoomInput::Up { pointer_id: p0 });
            prop_assert_eq!(u0.gesture, ZoomGesture::Cancelled);
            let u1 = model.handle(ZoomInput::Up { pointer_id: p1 });
            prop_assert_eq!(u1.gesture, ZoomGesture::Cancelled);
            let u2 = model.handle(ZoomInput::Up { pointer_id: p2 });
            prop_assert_eq!(u2.gesture, ZoomGesture::Idle);
        }
    }
}
