//! ABI.md boundary audit (Run 254, `2027-01-01T19:31:42Z` / `2027-01-01T13:31:42-0600`).
//!
//! This Rust property-based test exercises `id_worlds::world_session::graph_zoom`
//! purely on the native host side and does not export or call any Wasm32 guest
//! symbols (`plaza_*` in `pkgs/id/examples/roc-world/ABI.md` or `web_*` in
//! `pkgs/id/examples/roc-web-wasm/ABI.md`), nor the 3-callback native stdio ABI
//! (`roc_init`, `roc_update`, `roc_view` in `pkgs/id/examples/roc-stdio/platform.roc`).
//!
//! Audit result: no ABI signature, layout, ownership, or error-code drift found.

//! Property-based integration tests for `id_worlds::world_session::graph_zoom`.
//!
//! Covers arbitrary multi-touch state-machine fuzzing (scale clamping, finite
//! offsets, ordered pinch pointer IDs), exact focal-point preservation during
//! unclamped pinches, coincident-touchdown lazy baseline initialization,
//! pinch-to-single lift transitions, duplicate-pointer cancellation, and
//! unknown-pointer no-op isolation.

use id_worlds::world_session::graph_zoom::{
    GraphZoomModel, MAX_GRAPH_SCALE, MIN_GRAPH_SCALE, ViewportTransform, ZoomGesture, ZoomInput,
};
use proptest::prelude::*;

fn coord_strategy() -> impl Strategy<Value = f64> {
    -10_000.0f64..=10_000.0f64
}

fn zoom_input_strategy() -> impl Strategy<Value = ZoomInput> {
    prop_oneof![
        (0u64..5, coord_strategy(), coord_strategy())
            .prop_map(|(pointer_id, x, y)| { ZoomInput::Down { pointer_id, x, y } }),
        (0u64..6, coord_strategy(), coord_strategy())
            .prop_map(|(pointer_id, x, y)| { ZoomInput::Move { pointer_id, x, y } }),
        (0u64..6).prop_map(|pointer_id| ZoomInput::Up { pointer_id }),
        Just(ZoomInput::Cancel),
    ]
}

proptest! {
    /// Any arbitrary sequence of finite pointer events keeps `scale` finite and
    /// within `[MIN_GRAPH_SCALE, MAX_GRAPH_SCALE]`, keeps offsets finite, and
    /// preserves strict `first_pointer_id < second_pointer_id` ordering during `Pinch`.
    #[test]
    fn arbitrary_event_stream_preserves_bounds_and_ordered_pinch_ids(
        events in prop::collection::vec(zoom_input_strategy(), 0..80),
    ) {
        let mut model = GraphZoomModel::default();
        for event in events {
            let snap = model.handle(event);
            prop_assert!(snap.transform.scale.is_finite());
            prop_assert!(snap.transform.scale >= MIN_GRAPH_SCALE);
            prop_assert!(snap.transform.scale <= MAX_GRAPH_SCALE);
            prop_assert!(snap.transform.offset_x.is_finite());
            prop_assert!(snap.transform.offset_y.is_finite());

            if let ZoomGesture::Pinch {
                first_pointer_id,
                second_pointer_id,
            } = snap.gesture
            {
                prop_assert!(first_pointer_id < second_pointer_id);
            }
        }
    }

    /// During an unclamped pinch from the default transform, the world-space
    /// point under the initial midpoint stays locked under the new midpoint.
    #[test]
    fn unclamped_pinch_preserves_focal_world_point(
        cx0 in -500.0f64..=500.0f64,
        cy0 in -500.0f64..=500.0f64,
        half_dx in 5.0f64..=200.0f64,
        half_dy in -200.0f64..=200.0f64,
        shift_x in -300.0f64..=300.0f64,
        shift_y in -300.0f64..=300.0f64,
        factor in 0.55f64..=3.90f64,
        p1 in 1u64..=100,
        p2 in 101u64..=200,
    ) {
        let mut model = GraphZoomModel::default();
        let x1 = cx0 - half_dx;
        let y1 = cy0 - half_dy;
        let x2 = cx0 + half_dx;
        let y2 = cy0 + half_dy;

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
        prop_assert_eq!(s2.transform, ViewportTransform::default());

        let cx1 = cx0 + shift_x;
        let cy1 = cy0 + shift_y;
        let _ = model.handle(ZoomInput::Move {
            pointer_id: p1,
            x: cx1 - half_dx * factor,
            y: cy1 - half_dy * factor,
        });
        let after = model.handle(ZoomInput::Move {
            pointer_id: p2,
            x: cx1 + half_dx * factor,
            y: cy1 + half_dy * factor,
        });

        prop_assert!((after.transform.scale - factor).abs() < 1e-6);
        let world_x_after = (cx1 - after.transform.offset_x) / after.transform.scale;
        let world_y_after = (cy1 - after.transform.offset_y) / after.transform.scale;
        prop_assert!((world_x_after - cx0).abs() < 1e-5);
        prop_assert!((world_y_after - cy0).abs() < 1e-5);
    }

    /// Two pointers touching down at the exact same coordinates enter `Pinch`
    /// with no NaN/Inf, leave the transform unchanged, lazily establish the
    /// baseline on the first separating move, and scale cleanly on the next move.
    #[test]
    fn coincident_touchdown_lazily_initializes_baseline_without_nan(
        x in -1_000.0f64..=1_000.0f64,
        y in -1_000.0f64..=1_000.0f64,
        sep in 10.0f64..=200.0f64,
        scale_mul in 0.6f64..=3.5f64,
    ) {
        let mut model = GraphZoomModel::default();
        let _ = model.handle(ZoomInput::Down {
            pointer_id: 1,
            x,
            y,
        });
        let coincident = model.handle(ZoomInput::Down {
            pointer_id: 2,
            x,
            y,
        });
        prop_assert_eq!(
            coincident.gesture,
            ZoomGesture::Pinch {
                first_pointer_id: 1,
                second_pointer_id: 2,
            }
        );
        prop_assert_eq!(coincident.transform, ViewportTransform::default());

        // First separating move captures the non-zero baseline without jumping transform.
        let baseline_snap = model.handle(ZoomInput::Move {
            pointer_id: 2,
            x: x + sep,
            y,
        });
        prop_assert_eq!(baseline_snap.transform, ViewportTransform::default());

        // Second separating move scales relative to the captured baseline.
        let scaled = model.handle(ZoomInput::Move {
            pointer_id: 2,
            x: x + sep * scale_mul,
            y,
        });
        prop_assert!((scaled.transform.scale - scale_mul).abs() < 1e-6);
        prop_assert!(scaled.transform.offset_x.is_finite());
        prop_assert!(scaled.transform.offset_y.is_finite());
    }

    /// Lifting one contact from an active pinch transitions cleanly to `Single`
    /// with the remaining pointer ID while preserving the transform; lifting the
    /// remaining contact returns to `Idle`.
    #[test]
    fn lifting_one_pinch_contact_transitions_to_single_and_preserves_transform(
        p1 in 0u64..=50,
        p2 in 51u64..=100,
        lift_first in any::<bool>(),
        dx in 10.0f64..=100.0f64,
    ) {
        let mut model = GraphZoomModel::default();
        let _ = model.handle(ZoomInput::Down {
            pointer_id: p1,
            x: 0.0,
            y: 0.0,
        });
        let _ = model.handle(ZoomInput::Down {
            pointer_id: p2,
            x: dx,
            y: 0.0,
        });
        let pinched = model.handle(ZoomInput::Move {
            pointer_id: p2,
            x: dx * 2.0,
            y: 0.0,
        });

        let (lifted, remaining) = if lift_first { (p1, p2) } else { (p2, p1) };
        let after_one_up = model.handle(ZoomInput::Up { pointer_id: lifted });
        prop_assert_eq!(
            after_one_up.gesture,
            ZoomGesture::Single {
                pointer_id: remaining,
            }
        );
        prop_assert_eq!(after_one_up.transform, pinched.transform);

        let after_both_up = model.handle(ZoomInput::Up {
            pointer_id: remaining,
        });
        prop_assert_eq!(after_both_up.gesture, ZoomGesture::Idle);
        prop_assert_eq!(after_both_up.transform, pinched.transform);
    }

    /// Duplicate pointer `Down` cancels until all contacts lift, while `Move`
    /// and `Up` on an unknown pointer ID are strict no-ops.
    #[test]
    fn duplicate_down_cancels_and_unknown_pointer_events_are_noops(
        p_active in 1u64..=50,
        p_unknown in 51u64..=100,
        x in coord_strategy(),
        y in coord_strategy(),
        nx in coord_strategy(),
        ny in coord_strategy(),
    ) {
        let mut model = GraphZoomModel::default();
        let single = model.handle(ZoomInput::Down {
            pointer_id: p_active,
            x,
            y,
        });
        prop_assert_eq!(
            single.gesture,
            ZoomGesture::Single {
                pointer_id: p_active,
            }
        );

        // Unknown Move and Up do not change gesture or transform.
        let after_unknown_move = model.handle(ZoomInput::Move {
            pointer_id: p_unknown,
            x: nx,
            y: ny,
        });
        prop_assert_eq!(after_unknown_move, single);
        let after_unknown_up = model.handle(ZoomInput::Up {
            pointer_id: p_unknown,
        });
        prop_assert_eq!(after_unknown_up, single);

        // Duplicate Down on already-active pointer triggers Cancelled until Up.
        let dup = model.handle(ZoomInput::Down {
            pointer_id: p_active,
            x: nx,
            y: ny,
        });
        prop_assert_eq!(dup.gesture, ZoomGesture::Cancelled);
        prop_assert_eq!(dup.transform, single.transform);

        let cleared = model.handle(ZoomInput::Up {
            pointer_id: p_active,
        });
        prop_assert_eq!(cleared.gesture, ZoomGesture::Idle);
    }
}
