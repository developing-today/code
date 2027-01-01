//! Property-based tests for `world_session::AndroidGestures` tap/click timing
//! bands, long-press synthesis, drag-move deduplication, multi-touch/subset
//! producer refusals, and disconnect cancellation.
//!
//! Refs #20785.

use id_worlds::world_session::{AndroidGestureOutput, AndroidGestures, TouchInput};
use proptest::prelude::*;

proptest! {
    #[test]
    fn stationary_release_classifies_click_by_250ms_threshold(
        pointer_id in 0_u32..=16_u32,
        x in 0_u16..=500_u16,
        y in 0_u16..=500_u16,
        down_ms in 0_u64..=10_000_000_u64,
        hold_ms in 0_u64..=1_000_u64,
    ) {
        let mut gestures = AndroidGestures::new();
        let down_out = gestures.handle(TouchInput::Down {
            pointer_id,
            x,
            y,
            at_ms: down_ms,
        });
        prop_assert_eq!(down_out.len(), 1);
        match &down_out[0] {
            AndroidGestureOutput::Frame(frame) => {
                prop_assert_eq!(frame["type"].as_str(), Some("pointer"));
                prop_assert_eq!(frame["event"].as_str(), Some("press"));
                prop_assert_eq!(frame["pointer_id"].as_u64(), Some(u64::from(pointer_id)));
                prop_assert_eq!(frame["x"].as_u64(), Some(u64::from(x)));
                prop_assert_eq!(frame["y"].as_u64(), Some(u64::from(y)));
            }
            other => prop_assert!(false, "expected press frame, got {:?}", other),
        }

        let up_ms = down_ms.saturating_add(hold_ms);
        let up_out = gestures.handle(TouchInput::Up {
            pointer_id,
            x,
            y,
            at_ms: up_ms,
        });
        prop_assert_eq!(up_out.len(), 1);
        match &up_out[0] {
            AndroidGestureOutput::Frame(frame) => {
                prop_assert_eq!(frame["event"].as_str(), Some("release"));
                prop_assert_eq!(frame["held_duration_ms"].as_u64(), Some(up_ms - down_ms));
                prop_assert_eq!(frame["is_click"].as_bool(), Some((up_ms - down_ms) < 250));
            }
            other => prop_assert!(false, "expected release frame, got {:?}", other),
        }

        // Disconnect after release emits nothing.
        prop_assert!(gestures.disconnect().is_empty());
    }

    #[test]
    fn stationary_hold_synthesizes_long_press_at_most_once_at_500ms(
        pointer_id in 0_u32..=16_u32,
        x in 0_u16..=500_u16,
        y in 0_u16..=500_u16,
        down_ms in 0_u64..=10_000_000_u64,
        before_delta in 0_u64..500_u64,
        after_delta in 500_u64..=5_000_u64,
    ) {
        let mut gestures = AndroidGestures::new();
        let _ = gestures.handle(TouchInput::Down {
            pointer_id,
            x,
            y,
            at_ms: down_ms,
        });

        // Strictly before 500ms: no long_press yet.
        let early = gestures.advance_time(down_ms.saturating_add(before_delta));
        prop_assert!(early.is_empty());

        // At or after 500ms: exactly one long_press frame.
        let at_long = gestures.advance_time(down_ms.saturating_add(after_delta));
        prop_assert_eq!(at_long.len(), 1);
        match &at_long[0] {
            AndroidGestureOutput::Frame(frame) => {
                prop_assert_eq!(frame["event"].as_str(), Some("long_press"));
                prop_assert_eq!(frame["pointer_id"].as_u64(), Some(u64::from(pointer_id)));
                prop_assert_eq!(frame["x"].as_u64(), Some(u64::from(x)));
                prop_assert_eq!(frame["y"].as_u64(), Some(u64::from(y)));
            }
            other => prop_assert!(false, "expected long_press frame, got {:?}", other),
        }

        // Advancing further never emits a duplicate long_press.
        let later = gestures.advance_time(down_ms.saturating_add(after_delta).saturating_add(1_000));
        prop_assert!(later.is_empty());
    }

    #[test]
    fn drag_move_deduplicates_same_cell_and_disables_click_and_long_press(
        pointer_id in 0_u32..=8_u32,
        x0 in 0_u16..=200_u16,
        y0 in 0_u16..=200_u16,
        dx in 1_u16..=20_u16,
        dy in 0_u16..=20_u16,
        down_ms in 0_u64..=1_000_000_u64,
    ) {
        let mut gestures = AndroidGestures::new();
        let _ = gestures.handle(TouchInput::Down {
            pointer_id,
            x: x0,
            y: y0,
            at_ms: down_ms,
        });

        // Same-cell move emits nothing.
        prop_assert!(gestures.handle(TouchInput::Move { pointer_id, x: x0, y: y0 }).is_empty(), "assertion failed");

        // Different-cell move emits drag_move.
        let x1 = x0.saturating_add(dx);
        let y1 = y0.saturating_add(dy);
        let moved = gestures.handle(TouchInput::Move { pointer_id, x: x1, y: y1 });
        prop_assert_eq!(moved.len(), 1);
        match &moved[0] {
            AndroidGestureOutput::Frame(frame) => {
                prop_assert_eq!(frame["event"].as_str(), Some("drag_move"));
                prop_assert_eq!(frame["x"].as_u64(), Some(u64::from(x1)));
                prop_assert_eq!(frame["y"].as_u64(), Some(u64::from(y1)));
            }
            other => prop_assert!(false, "expected drag_move frame, got {:?}", other),
        }

        // Once moved, advancing past 500ms does not synthesize long_press.
        prop_assert!(gestures.advance_time(down_ms.saturating_add(600)).is_empty());

        // Even if released quickly at the original cell, moved == true => is_click == false.
        let up = gestures.handle(TouchInput::Up {
            pointer_id,
            x: x0,
            y: y0,
            at_ms: down_ms.saturating_add(50),
        });
        prop_assert_eq!(up.len(), 1);
        match &up[0] {
            AndroidGestureOutput::Frame(frame) => {
                prop_assert_eq!(frame["event"].as_str(), Some("release"));
                prop_assert_eq!(frame["is_click"].as_bool(), Some(false));
            }
            other => prop_assert!(false, "expected release frame, got {:?}", other),
        }
    }

    #[test]
    fn second_contact_and_non_v1_gestures_are_explicitly_refused_and_disconnect_cancels(
        p1 in 0_u32..=10_u32,
        p2 in 11_u32..=20_u32,
        x in 0_u16..=300_u16,
        y in 0_u16..=300_u16,
        dx in -50_i64..=50_i64,
        dy in -50_i64..=50_i64,
    ) {
        let mut gestures = AndroidGestures::new();
        let _ = gestures.handle(TouchInput::Down {
            pointer_id: p1,
            x,
            y,
            at_ms: 1_000,
        });

        // Second simultaneous contact is refused as multi_touch_deferred.
        let second = gestures.handle(TouchInput::Down {
            pointer_id: p2,
            x,
            y,
            at_ms: 1_010,
        });
        prop_assert_eq!(second.len(), 1);
        match &second[0] {
            AndroidGestureOutput::Refused { gesture, reason } => {
                prop_assert_eq!(*gesture, "press");
                prop_assert_eq!(reason.as_str(), "multi_touch_deferred");
            }
            other => prop_assert!(false, "expected multi-touch refusal, got {:?}", other),
        }

        // Non-v1 subset gestures are refused explicitly.
        let pinch = gestures.handle(TouchInput::PinchStart);
        prop_assert_eq!(pinch.len(), 1);
        prop_assert!(matches!(
            &pinch[0],
            AndroidGestureOutput::Refused { gesture: "pinch", reason } if reason == "gesture_not_in_subset"
        ), "assertion failed");

        let hover = gestures.handle(TouchInput::StylusHover { x, y });
        prop_assert_eq!(hover.len(), 1);
        prop_assert!(matches!(
            &hover[0],
            AndroidGestureOutput::Refused { reason, .. } if reason == "hover_unsupported"
        ), "assertion failed");

        let sec = gestures.handle(TouchInput::SecondaryDown { x, y });
        prop_assert_eq!(sec.len(), 1);
        prop_assert!(matches!(
            &sec[0],
            AndroidGestureOutput::Refused { reason, .. } if reason == "no_secondary_button"
        ), "assertion failed");

        // Pan always emits a scroll frame on primary pointer 0.
        let pan = gestures.handle(TouchInput::Pan { x, y, dx, dy });
        prop_assert_eq!(pan.len(), 1);
        match &pan[0] {
            AndroidGestureOutput::Frame(frame) => {
                prop_assert_eq!(frame["event"].as_str(), Some("scroll"));
                prop_assert_eq!(frame["pointer_id"].as_u64(), Some(0));
                prop_assert_eq!(frame["dx"].as_i64(), Some(dx));
                prop_assert_eq!(frame["dy"].as_i64(), Some(dy));
            }
            other => prop_assert!(false, "expected scroll frame, got {:?}", other),
        }

        // Disconnect closes the active primary press with cancel, then becomes idle.
        let disc = gestures.disconnect();
        prop_assert_eq!(disc.len(), 1);
        match &disc[0] {
            AndroidGestureOutput::Frame(frame) => {
                prop_assert_eq!(frame["event"].as_str(), Some("cancel"));
                prop_assert_eq!(frame["pointer_id"].as_u64(), Some(u64::from(p1)));
            }
            other => prop_assert!(false, "expected cancel frame on disconnect, got {:?}", other),
        }
        prop_assert!(gestures.disconnect().is_empty());
    }
}
