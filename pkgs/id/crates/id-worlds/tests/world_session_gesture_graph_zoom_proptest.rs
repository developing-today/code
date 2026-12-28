//! Property-based tests for `world_session` Android gesture translation and
//! local graph viewport zoom invariants (Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_worlds::world_session::graph_zoom::{
    GraphZoomModel, MAX_GRAPH_SCALE, MIN_GRAPH_SCALE, ViewportTransform, ZoomGesture, ZoomInput,
};
use id_worlds::world_session::{AndroidGestureOutput, AndroidGestures, TouchInput};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn android_gestures_tap_long_press_drag_and_refusal_invariants(
        pointer_id in any::<u32>(),
        other_pointer_id in any::<u32>(),
        x in any::<u16>(),
        y in any::<u16>(),
        x2 in any::<u16>(),
        y2 in any::<u16>(),
        down_ms in 0u64..10_000_000,
        hold_delta_ms in 0u64..1_000,
        dx in -1_000i64..=1_000,
        dy in -1_000i64..=1_000,
    ) {
        let mut gestures = AndroidGestures::new();

        // Down starts a single active press and emits a Press frame.
        let down_out = gestures.handle(TouchInput::Down {
            pointer_id,
            x,
            y,
            at_ms: down_ms,
        });
        prop_assert_eq!(down_out.len(), 1);
        match &down_out[0] {
            AndroidGestureOutput::Frame(val) => {
                prop_assert_eq!(val.get("type").and_then(|v| v.as_str()), Some("pointer"));
                prop_assert_eq!(val.get("event").and_then(|v| v.as_str()), Some("press"));
                prop_assert_eq!(val.get("pointer_id").and_then(|v| v.as_u64()), Some(u64::from(pointer_id)));
                prop_assert_eq!(val.get("x").and_then(|v| v.as_u64()), Some(u64::from(x)));
                prop_assert_eq!(val.get("y").and_then(|v| v.as_u64()), Some(u64::from(y)));
            }
            AndroidGestureOutput::Refused { .. } => prop_assert!(false, "initial Down must not be refused"),
        }

        // A second simultaneous contact is always refused with multi_touch_deferred.
        let second_out = gestures.handle(TouchInput::Down {
            pointer_id: other_pointer_id,
            x: x2,
            y: y2,
            at_ms: down_ms.saturating_add(1),
        });
        prop_assert_eq!(
            second_out,
            vec![AndroidGestureOutput::Refused {
                gesture: "press",
                reason: "multi_touch_deferred".to_owned(),
            }]
        );

        // Late Up with timestamp strictly before down_at_ms is ignored.
        if down_ms > 0 {
            let stale_up = gestures.handle(TouchInput::Up {
                pointer_id,
                x,
                y,
                at_ms: down_ms - 1,
            });
            prop_assert!(stale_up.is_empty());
        }

        // Advancing time past 500ms synthesizes long_press at most once.
        let lp_early = gestures.advance_time(down_ms.saturating_add(499));
        prop_assert!(lp_early.is_empty());
        let lp_at = gestures.advance_time(down_ms.saturating_add(500));
        prop_assert_eq!(lp_at.len(), 1);
        match &lp_at[0] {
            AndroidGestureOutput::Frame(val) => {
                prop_assert_eq!(val.get("event").and_then(|v| v.as_str()), Some("long_press"));
            }
            AndroidGestureOutput::Refused { .. } => prop_assert!(false, "expected long_press frame"),
        }
        let lp_repeat = gestures.advance_time(down_ms.saturating_add(900));
        prop_assert!(lp_repeat.is_empty());

        // Release resolves held_duration_ms and click classification deterministically.
        let up_ms = down_ms.saturating_add(hold_delta_ms);
        let up_out = gestures.handle(TouchInput::Up {
            pointer_id,
            x,
            y,
            at_ms: up_ms,
        });
        prop_assert_eq!(up_out.len(), 1);
        match &up_out[0] {
            AndroidGestureOutput::Frame(val) => {
                prop_assert_eq!(val.get("event").and_then(|v| v.as_str()), Some("release"));
                prop_assert_eq!(val.get("held_duration_ms").and_then(|v| v.as_u64()), Some(hold_delta_ms));
                prop_assert_eq!(val.get("is_click").and_then(|v| v.as_bool()), Some(hold_delta_ms < 250));
            }
            AndroidGestureOutput::Refused { .. } => prop_assert!(false, "expected release frame"),
        }

        // Disconnect when idle emits nothing; Pan emits scroll; unsupported gestures refuse explicitly.
        prop_assert!(gestures.disconnect().is_empty());
        let pan_out = gestures.handle(TouchInput::Pan { x, y, dx, dy });
        prop_assert_eq!(pan_out.len(), 1);
        match &pan_out[0] {
            AndroidGestureOutput::Frame(val) => {
                prop_assert_eq!(val.get("event").and_then(|v| v.as_str()), Some("scroll"));
                prop_assert_eq!(val.get("dx").and_then(|v| v.as_i64()), Some(dx));
                prop_assert_eq!(val.get("dy").and_then(|v| v.as_i64()), Some(dy));
            }
            AndroidGestureOutput::Refused { .. } => prop_assert!(false, "expected scroll frame"),
        }
        prop_assert_eq!(
            gestures.handle(TouchInput::PinchStart),
            vec![AndroidGestureOutput::Refused {
                gesture: "pinch",
                reason: "gesture_not_in_subset".to_owned(),
            }]
        );
        prop_assert_eq!(
            gestures.handle(TouchInput::StylusHover { x, y }),
            vec![AndroidGestureOutput::Refused {
                gesture: "hover",
                reason: "hover_unsupported".to_owned(),
            }]
        );
        prop_assert_eq!(
            gestures.handle(TouchInput::SecondaryDown { x, y }),
            vec![AndroidGestureOutput::Refused {
                gesture: "secondary_press",
                reason: "no_secondary_button".to_owned(),
            }]
        );
    }

    #[test]
    fn graph_zoom_model_scale_clamp_and_focal_point_invariants(
        id1 in 0u64..1_000,
        id2_offset in 1u64..1_000,
        cx in -500.0f64..500.0,
        cy in -500.0f64..500.0,
        half_span in 5.0f64..200.0,
        factor in 0.1f64..8.0,
    ) {
        let id2 = id1.saturating_add(id2_offset);
        let mut model = GraphZoomModel::default();

        let s1 = model.handle(ZoomInput::Down {
            pointer_id: id2,
            x: cx + half_span,
            y: cy,
        });
        prop_assert_eq!(s1.gesture, ZoomGesture::Single { pointer_id: id2 });

        let s2 = model.handle(ZoomInput::Down {
            pointer_id: id1,
            x: cx - half_span,
            y: cy,
        });
        prop_assert_eq!(
            s2.gesture,
            ZoomGesture::Pinch {
                first_pointer_id: id1,
                second_pointer_id: id2,
            }
        );

        let scaled_span = half_span * factor;
        let _ = model.handle(ZoomInput::Move {
            pointer_id: id1,
            x: cx - scaled_span,
            y: cy,
        });
        let after = model.handle(ZoomInput::Move {
            pointer_id: id2,
            x: cx + scaled_span,
            y: cy,
        });

        prop_assert!(after.transform.scale.is_finite());
        prop_assert!(after.transform.offset_x.is_finite());
        prop_assert!(after.transform.offset_y.is_finite());
        prop_assert!(after.transform.scale >= MIN_GRAPH_SCALE);
        prop_assert!(after.transform.scale <= MAX_GRAPH_SCALE);

        let expected_scale = factor.clamp(MIN_GRAPH_SCALE, MAX_GRAPH_SCALE);
        prop_assert!((after.transform.scale - expected_scale).abs() < 1e-6);

        // Lifting both pointers transitions Pinch -> Single -> Idle.
        let s_one = model.handle(ZoomInput::Up { pointer_id: id1 });
        prop_assert_eq!(s_one.gesture, ZoomGesture::Single { pointer_id: id2 });
        let s_idle = model.handle(ZoomInput::Up { pointer_id: id2 });
        prop_assert_eq!(s_idle.gesture, ZoomGesture::Idle);
    }

    #[test]
    fn graph_zoom_model_non_finite_and_cancellation_invariants(
        id1 in 0u64..100,
        x in -200.0f64..200.0,
        y in -200.0f64..200.0,
    ) {
        let mut model = GraphZoomModel::default();
        let initial = ViewportTransform::default();

        // Non-finite Down coordinates are ignored without poisoning transform.
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let snap = model.handle(ZoomInput::Down {
                pointer_id: id1,
                x: bad,
                y,
            });
            prop_assert_eq!(snap.gesture, ZoomGesture::Idle);
            prop_assert_eq!(snap.transform, initial);
        }

        // Duplicate pointer Down cancels until all contacts lift or Cancel arrives.
        let _ = model.handle(ZoomInput::Down { pointer_id: id1, x, y });
        let dup = model.handle(ZoomInput::Down {
            pointer_id: id1,
            x: x + 10.0,
            y: y + 10.0,
        });
        prop_assert_eq!(dup.gesture, ZoomGesture::Cancelled);
        let reset = model.handle(ZoomInput::Cancel);
        prop_assert_eq!(reset.gesture, ZoomGesture::Idle);

        // Three simultaneous contacts enter Cancelled until all three lift.
        let id2 = id1 + 1;
        let id3 = id1 + 2;
        let _ = model.handle(ZoomInput::Down { pointer_id: id1, x, y });
        let _ = model.handle(ZoomInput::Down {
            pointer_id: id2,
            x: x + 20.0,
            y,
        });
        let third = model.handle(ZoomInput::Down {
            pointer_id: id3,
            x,
            y: y + 20.0,
        });
        prop_assert_eq!(third.gesture, ZoomGesture::Cancelled);
        prop_assert_eq!(model.handle(ZoomInput::Up { pointer_id: id1 }).gesture, ZoomGesture::Cancelled);
        prop_assert_eq!(model.handle(ZoomInput::Up { pointer_id: id2 }).gesture, ZoomGesture::Cancelled);
        prop_assert_eq!(model.handle(ZoomInput::Up { pointer_id: id3 }).gesture, ZoomGesture::Idle);
    }
}
