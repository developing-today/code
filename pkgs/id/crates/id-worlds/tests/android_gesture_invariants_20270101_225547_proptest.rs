//! Property-based invariant tests for `id_worlds::world_session::AndroidGestures` (`Refs #20785`).
//!
//! Exercises the public `AndroidGestures` shell bridge over `TouchInput`:
//! stationary tap vs slow-release click classification at the 250ms boundary,
//! single-shot `long_press` synthesis at 500ms, drag suppression of click and
//! long-press, wire-JSON optional field omission, refusal vocabulary for
//! unsupported gestures, late/non-active pointer filtering, pan scroll deltas,
//! and disconnect cancel synthesis.

use id_worlds::world_session::{AndroidGestureOutput, AndroidGestures, TouchInput};
use proptest::prelude::*;

fn expect_single_frame(outputs: &[AndroidGestureOutput]) -> Option<&serde_json::Value> {
    if outputs.len() != 1 {
        return None;
    }
    match &outputs[0] {
        AndroidGestureOutput::Frame(val) => Some(val),
        AndroidGestureOutput::Refused { .. } => None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_stationary_tap_click_classification_at_250ms_boundary(
        pointer_id in any::<u32>(),
        x in any::<u16>(),
        y in any::<u16>(),
        down_ms in 0_u64..1_000_000_000,
        held_ms in 0_u64..1_000,
    ) {
        let mut gestures = AndroidGestures::new();
        let down_out = gestures.handle(TouchInput::Down {
            pointer_id,
            x,
            y,
            at_ms: down_ms,
        });
        let Some(press) = expect_single_frame(&down_out) else {
            prop_assert!(false, "Down must emit one press frame");
            return Ok(());
        };
        prop_assert_eq!(&press["type"], "pointer");
        prop_assert_eq!(&press["event"], "press");
        prop_assert_eq!(&press["environment"], "android");
        prop_assert_eq!(press["pointer_id"].as_u64(), Some(u64::from(pointer_id)));
        prop_assert_eq!(press["x"].as_u64(), Some(u64::from(x)));
        prop_assert_eq!(press["y"].as_u64(), Some(u64::from(y)));
        prop_assert!(press.get("button").is_none());
        prop_assert!(press.get("held_duration_ms").is_none());
        prop_assert!(press.get("is_click").is_none());

        let up_out = gestures.handle(TouchInput::Up {
            pointer_id,
            x,
            y,
            at_ms: down_ms.saturating_add(held_ms),
        });
        let Some(release) = expect_single_frame(&up_out) else {
            prop_assert!(false, "Up must emit one release frame");
            return Ok(());
        };
        prop_assert_eq!(&release["event"], "release");
        prop_assert_eq!(&release["button"], "primary");
        prop_assert_eq!(release["held_duration_ms"].as_u64(), Some(held_ms));
        prop_assert_eq!(release["is_click"].as_bool(), Some(held_ms < 250));

        // After release, no open press remains so disconnect emits nothing.
        prop_assert!(gestures.disconnect().is_empty());
    }

    #[test]
    fn prop_coalesced_release_on_different_cell_is_never_click(
        pointer_id in any::<u32>(),
        x1 in any::<u16>(),
        y1 in any::<u16>(),
        x2 in any::<u16>(),
        y2 in any::<u16>(),
        down_ms in 0_u64..1_000_000,
        held_ms in 0_u64..250,
    ) {
        prop_assume!((x1, y1) != (x2, y2));
        let mut gestures = AndroidGestures::new();
        let _ = gestures.handle(TouchInput::Down {
            pointer_id,
            x: x1,
            y: y1,
            at_ms: down_ms,
        });
        let up_out = gestures.handle(TouchInput::Up {
            pointer_id,
            x: x2,
            y: y2,
            at_ms: down_ms.saturating_add(held_ms),
        });
        let Some(release) = expect_single_frame(&up_out) else {
            prop_assert!(false, "Up must emit one release frame");
            return Ok(());
        };
        prop_assert_eq!(release["is_click"].as_bool(), Some(false));
        prop_assert_eq!(release["x"].as_u64(), Some(u64::from(x2)));
        prop_assert_eq!(release["y"].as_u64(), Some(u64::from(y2)));
    }

    #[test]
    fn prop_drag_suppresses_long_press_and_click_and_tracks_last_cell_on_cancel(
        pointer_id in any::<u32>(),
        x0 in any::<u16>(),
        y0 in any::<u16>(),
        x1 in any::<u16>(),
        y1 in any::<u16>(),
        down_ms in 0_u64..1_000_000,
    ) {
        prop_assume!((x0, y0) != (x1, y1));
        let mut gestures = AndroidGestures::new();
        let _ = gestures.handle(TouchInput::Down {
            pointer_id,
            x: x0,
            y: y0,
            at_ms: down_ms,
        });

        // Same-cell move emits nothing.
        let same_cell = gestures.handle(TouchInput::Move { pointer_id, x: x0, y: y0 });
        prop_assert!(same_cell.is_empty());

        // Moving to a new cell emits one drag_move frame.
        let move_out = gestures.handle(TouchInput::Move { pointer_id, x: x1, y: y1 });
        let Some(drag) = expect_single_frame(&move_out) else {
            prop_assert!(false, "Move to distinct cell must emit drag_move");
            return Ok(());
        };
        prop_assert_eq!(&drag["event"], "drag_move");
        prop_assert_eq!(drag["x"].as_u64(), Some(u64::from(x1)));
        prop_assert_eq!(drag["y"].as_u64(), Some(u64::from(y1)));

        // Once moved, advancing past 500ms never synthesizes long_press.
        prop_assert!(gestures.advance_time(down_ms.saturating_add(1_000)).is_empty());

        // Cancel reports the last dragged cell, not the initial down cell.
        let cancel_out = gestures.handle(TouchInput::Cancel { pointer_id });
        let Some(cancel) = expect_single_frame(&cancel_out) else {
            prop_assert!(false, "Cancel must emit one cancel frame");
            return Ok(());
        };
        prop_assert_eq!(&cancel["event"], "cancel");
        prop_assert_eq!(cancel["x"].as_u64(), Some(u64::from(x1)));
        prop_assert_eq!(cancel["y"].as_u64(), Some(u64::from(y1)));
    }

    #[test]
    fn prop_stationary_hold_synthesizes_long_press_exactly_once(
        pointer_id in any::<u32>(),
        x in any::<u16>(),
        y in any::<u16>(),
        down_ms in 0_u64..1_000_000,
        before_delta in 0_u64..500,
        after_delta in 500_u64..2_000,
    ) {
        let mut gestures = AndroidGestures::new();
        let _ = gestures.handle(TouchInput::Down {
            pointer_id,
            x,
            y,
            at_ms: down_ms,
        });

        // Before 500ms: no long_press.
        prop_assert!(gestures.advance_time(down_ms.saturating_add(before_delta)).is_empty());

        // At or past 500ms: exactly one long_press at down cell.
        let first = gestures.advance_time(down_ms.saturating_add(after_delta));
        let Some(lp) = expect_single_frame(&first) else {
            prop_assert!(false, "advance_time >= 500ms must emit long_press");
            return Ok(());
        };
        prop_assert_eq!(&lp["event"], "long_press");
        prop_assert_eq!(lp["pointer_id"].as_u64(), Some(u64::from(pointer_id)));
        prop_assert_eq!(lp["x"].as_u64(), Some(u64::from(x)));
        prop_assert_eq!(lp["y"].as_u64(), Some(u64::from(y)));

        // Subsequent advance_time calls never re-emit long_press.
        prop_assert!(gestures.advance_time(down_ms.saturating_add(after_delta).saturating_add(500)).is_empty());
    }

    #[test]
    fn prop_unsupported_gestures_report_exact_wire_refusal_reasons(
        x in any::<u16>(),
        y in any::<u16>(),
    ) {
        let mut gestures = AndroidGestures::new();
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
    fn prop_late_up_and_non_active_pointer_are_ignored(
        p1 in any::<u32>(),
        p2 in any::<u32>(),
        x in any::<u16>(),
        y in any::<u16>(),
        down_ms in 10_u64..1_000_000,
        earlier_delta in 1_u64..10,
    ) {
        prop_assume!(p1 != p2);
        let mut gestures = AndroidGestures::new();
        let _ = gestures.handle(TouchInput::Down {
            pointer_id: p1,
            x,
            y,
            at_ms: down_ms,
        });

        // Earlier timestamp Up on same pointer_id is ignored (cannot end newer press).
        let stale_up = gestures.handle(TouchInput::Up {
            pointer_id: p1,
            x,
            y,
            at_ms: down_ms - earlier_delta,
        });
        prop_assert!(stale_up.is_empty());

        // Move/Up/Cancel for non-active pointer_id are ignored.
        let other_move = gestures.handle(TouchInput::Move { pointer_id: p2, x, y });
        prop_assert!(other_move.is_empty());
        let other_up = gestures.handle(TouchInput::Up { pointer_id: p2, x, y, at_ms: down_ms + 5 });
        prop_assert!(other_up.is_empty());
        let other_cancel = gestures.handle(TouchInput::Cancel { pointer_id: p2 });
        prop_assert!(other_cancel.is_empty());

        // Active press p1 is still alive, so disconnect emits cancel for p1.
        let disc = gestures.disconnect();
        let Some(cancel) = expect_single_frame(&disc) else {
            prop_assert!(false, "disconnect must cancel active press");
            return Ok(());
        };
        prop_assert_eq!(&cancel["event"], "cancel");
        prop_assert_eq!(cancel["pointer_id"].as_u64(), Some(u64::from(p1)));
    }

    #[test]
    fn prop_pan_emits_scroll_with_primary_pointer_and_exact_deltas(
        x in any::<u16>(),
        y in any::<u16>(),
        dx in any::<i64>(),
        dy in any::<i64>(),
    ) {
        let mut gestures = AndroidGestures::new();
        let out = gestures.handle(TouchInput::Pan { x, y, dx, dy });
        let Some(scroll) = expect_single_frame(&out) else {
            prop_assert!(false, "Pan must emit one scroll frame");
            return Ok(());
        };
        prop_assert_eq!(&scroll["event"], "scroll");
        prop_assert_eq!(&scroll["environment"], "android");
        prop_assert_eq!(scroll["pointer_id"].as_u64(), Some(0));
        prop_assert_eq!(scroll["x"].as_u64(), Some(u64::from(x)));
        prop_assert_eq!(scroll["y"].as_u64(), Some(u64::from(y)));
        prop_assert_eq!(scroll["dx"].as_i64(), Some(dx));
        prop_assert_eq!(scroll["dy"].as_i64(), Some(dy));
        prop_assert!(scroll.get("button").is_none());
        prop_assert!(scroll.get("is_click").is_none());
    }
}
