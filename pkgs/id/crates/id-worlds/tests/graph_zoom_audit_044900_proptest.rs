//! Property-based and boundary audit tests for `id_worlds::world_session::graph_zoom`
//! (`pkgs/id/crates/id-worlds/src/world_session/graph_zoom.rs`).
//!
//! Refs #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_worlds::world_session::graph_zoom::{
    GraphZoomModel, MAX_GRAPH_SCALE, MIN_GRAPH_SCALE, ViewportTransform, ZoomGesture, ZoomInput,
    ZoomSnapshot,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn pinch_preserves_focal_point_and_pure_translation_preserves_scale(
        x1 in -1_000.0f64..1_000.0,
        y1 in -1_000.0f64..1_000.0,
        dx_init in 20.0f64..200.0,
        dy_init in 20.0f64..200.0,
        pan_x in -500.0f64..500.0,
        pan_y in -500.0f64..500.0,
        factor in 0.6f64..3.5,
    ) {
        let x2 = x1 + dx_init;
        let y2 = y1 + dy_init;

        let mut model = GraphZoomModel::default();
        let _ = model.handle(ZoomInput::Down { pointer_id: 1, x: x1, y: y1 });
        let start = model.handle(ZoomInput::Down { pointer_id: 2, x: x2, y: y2 });
        let cx0 = x1 / 2.0 + x2 / 2.0;
        let cy0 = y1 / 2.0 + y2 / 2.0;

        // World point under the baseline centroid before moving.
        let world_x = (cx0 - start.transform.offset_x) / start.transform.scale;
        let world_y = (cy0 - start.transform.offset_y) / start.transform.scale;

        // Apply pure translation first: moving both contacts by (pan_x, pan_y)
        // must keep scale at 1.0 and shift offset by (pan_x, pan_y).
        let _ = model.handle(ZoomInput::Move {
            pointer_id: 1,
            x: x1 + pan_x,
            y: y1 + pan_y,
        });
        let panned = model.handle(ZoomInput::Move {
            pointer_id: 2,
            x: x2 + pan_x,
            y: y2 + pan_y,
        });
        prop_assert!((panned.transform.scale - 1.0).abs() < 1e-9);
        prop_assert!((panned.transform.offset_x - pan_x).abs() < 1e-9);
        prop_assert!((panned.transform.offset_y - pan_y).abs() < 1e-9);

        // Now scale symmetrically around the translated centroid by `factor`.
        let cx1 = cx0 + pan_x;
        let cy1 = cy0 + pan_y;
        let half_dx = (dx_init / 2.0) * factor;
        let half_dy = (dy_init / 2.0) * factor;
        let _ = model.handle(ZoomInput::Move {
            pointer_id: 1,
            x: cx1 - half_dx,
            y: cy1 - half_dy,
        });
        let zoomed = model.handle(ZoomInput::Move {
            pointer_id: 2,
            x: cx1 + half_dx,
            y: cy1 + half_dy,
        });

        let expected_scale = factor.clamp(MIN_GRAPH_SCALE, MAX_GRAPH_SCALE);
        prop_assert!((zoomed.transform.scale - expected_scale).abs() < 1e-9);

        // Focal-point preservation: the baseline world coordinate maps back to (cx1, cy1).
        let mapped_x = zoomed.transform.offset_x + zoomed.transform.scale * world_x;
        let mapped_y = zoomed.transform.offset_y + zoomed.transform.scale * world_y;
        prop_assert!((mapped_x - cx1).abs() < 1e-6, "mapped_x={mapped_x} cx1={cx1}");
        prop_assert!((mapped_y - cy1).abs() < 1e-6, "mapped_y={mapped_y} cy1={cy1}");
    }

    #[test]
    fn pinch_pointer_ids_are_sorted_and_lifting_either_returns_remaining_single(
        p_a in any::<u64>(),
        p_b in any::<u64>(),
        lift_first in any::<bool>(),
        x1 in -500.0f64..500.0,
        y1 in -500.0f64..500.0,
        dx in 1.0f64..200.0,
    ) {
        prop_assume!(p_a != p_b);
        let (lo, hi) = if p_a < p_b { (p_a, p_b) } else { (p_b, p_a) };

        let mut model = GraphZoomModel::default();
        let down_a = model.handle(ZoomInput::Down { pointer_id: p_a, x: x1, y: y1 });
        prop_assert_eq!(down_a.gesture, ZoomGesture::Single { pointer_id: p_a });

        let down_b = model.handle(ZoomInput::Down { pointer_id: p_b, x: x1 + dx, y: y1 });
        prop_assert_eq!(
            down_b.gesture,
            ZoomGesture::Pinch {
                first_pointer_id: lo,
                second_pointer_id: hi,
            }
        );

        let lifted = if lift_first { lo } else { hi };
        let remaining = if lift_first { hi } else { lo };
        let after_lift = model.handle(ZoomInput::Up { pointer_id: lifted });
        prop_assert_eq!(after_lift.gesture, ZoomGesture::Single { pointer_id: remaining });
        prop_assert_eq!(after_lift.transform, down_b.transform);

        let after_all = model.handle(ZoomInput::Up { pointer_id: remaining });
        prop_assert_eq!(after_all.gesture, ZoomGesture::Idle);
        prop_assert_eq!(after_all.transform, down_b.transform);
    }

    #[test]
    fn duplicate_down_cancels_until_all_active_contacts_lift(
        p1 in 0u64..1_000,
        p2 in 1_000u64..2_000,
        dup_on_second in any::<bool>(),
        x in -200.0f64..200.0,
        y in -200.0f64..200.0,
        mx in -200.0f64..200.0,
        my in -200.0f64..200.0,
    ) {
        let mut model = GraphZoomModel::default();
        let _ = model.handle(ZoomInput::Down { pointer_id: p1, x, y });
        let before_dup = if dup_on_second {
            model.handle(ZoomInput::Down { pointer_id: p2, x: x + 40.0, y })
        } else {
            model.handle(ZoomInput::Move { pointer_id: p1, x, y })
        };

        let dup_id = if dup_on_second { p2 } else { p1 };
        let cancelled = model.handle(ZoomInput::Down { pointer_id: dup_id, x: mx, y: my });
        prop_assert_eq!(cancelled.gesture, ZoomGesture::Cancelled);
        prop_assert_eq!(cancelled.transform, before_dup.transform);

        // Moves while cancelled must never alter gesture or transform.
        let ignored_move = model.handle(ZoomInput::Move { pointer_id: p1, x: mx + 100.0, y: my + 100.0 });
        prop_assert_eq!(ignored_move, cancelled);

        if dup_on_second {
            let still_cancelled = model.handle(ZoomInput::Up { pointer_id: p1 });
            prop_assert_eq!(still_cancelled.gesture, ZoomGesture::Cancelled);
            let idle = model.handle(ZoomInput::Up { pointer_id: p2 });
            prop_assert_eq!(idle.gesture, ZoomGesture::Idle);
        } else {
            let idle = model.handle(ZoomInput::Up { pointer_id: p1 });
            prop_assert_eq!(idle.gesture, ZoomGesture::Idle);
        }
    }
}

#[test]
fn coincident_start_defers_baseline_until_nonzero_separation() {
    let mut model = GraphZoomModel::default();
    let _ = model.handle(ZoomInput::Down {
        pointer_id: 1,
        x: 50.0,
        y: 50.0,
    });
    let start = model.handle(ZoomInput::Down {
        pointer_id: 2,
        x: 50.0,
        y: 50.0,
    });
    assert_eq!(
        start.gesture,
        ZoomGesture::Pinch {
            first_pointer_id: 1,
            second_pointer_id: 2,
        }
    );
    assert_eq!(start.transform, ViewportTransform::default());

    // First non-zero separation establishes the baseline without mutating transform.
    let separated = model.handle(ZoomInput::Move {
        pointer_id: 2,
        x: 70.0,
        y: 50.0,
    });
    assert_eq!(separated.transform, ViewportTransform::default());

    // Doubling distance from 20 to 40 doubles scale to 2.0.
    let doubled = model.handle(ZoomInput::Move {
        pointer_id: 2,
        x: 90.0,
        y: 50.0,
    });
    assert!((doubled.transform.scale - 2.0).abs() < 1e-9);
    assert!(doubled.transform.offset_x.is_finite());
    assert!(doubled.transform.offset_y.is_finite());
}

#[test]
fn unknown_move_and_up_events_are_no_ops_and_subnormal_coords_stay_finite() {
    let mut model = GraphZoomModel::default();
    let idle = ZoomSnapshot {
        gesture: ZoomGesture::Idle,
        transform: ViewportTransform::default(),
    };

    assert_eq!(
        model.handle(ZoomInput::Move {
            pointer_id: 99,
            x: 1.0,
            y: 2.0
        }),
        idle
    );
    assert_eq!(model.handle(ZoomInput::Up { pointer_id: 99 }), idle);

    // Subnormal initial separation must never produce NaN or out-of-bounds scale.
    let tiny = f64::MIN_POSITIVE / 16.0;
    let _ = model.handle(ZoomInput::Down {
        pointer_id: 1,
        x: 0.0,
        y: 0.0,
    });
    let _ = model.handle(ZoomInput::Down {
        pointer_id: 2,
        x: tiny,
        y: 0.0,
    });
    let snap = model.handle(ZoomInput::Move {
        pointer_id: 2,
        x: 1.0,
        y: 0.0,
    });
    assert!(snap.transform.scale.is_finite());
    assert!((MIN_GRAPH_SCALE..=MAX_GRAPH_SCALE).contains(&snap.transform.scale));
    assert!(snap.transform.offset_x.is_finite());
    assert!(snap.transform.offset_y.is_finite());

    // Lifting an unrelated pointer while pinching leaves pinch active.
    let still_pinch = model.handle(ZoomInput::Up { pointer_id: 42 });
    assert_eq!(still_pinch, snap);
}
