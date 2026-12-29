//! Property-based tests for `id_worlds::world_session` Android gesture
//! translation (`src/world_session/gesture.rs`, Refs #20785).

use id_worlds::world_session::{AndroidGestureOutput, AndroidGestures, TouchInput};
use proptest::prelude::*;

proptest! {
    #[test]
    fn tap_release_classifies_click_by_default_250ms_threshold(
        pointer_id in any::<u32>(),
        x in any::<u16>(),
        y in any::<u16>(),
        down_ms in 0u64..=1_000_000u64,
        delta_ms in 0u64..=1_000u64,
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
            AndroidGestureOutput::Frame(val) => {
                prop_assert_eq!(val.get("event").and_then(serde_json::Value::as_str), Some("press"));
            }
            AndroidGestureOutput::Refused { .. } => {
                return Err(TestCaseError::fail("expected press frame on primary Down".to_owned()));
            }
        }

        let up_out = gestures.handle(TouchInput::Up {
            pointer_id,
            x,
            y,
            at_ms: down_ms + delta_ms,
        });
        prop_assert_eq!(up_out.len(), 1);
        match &up_out[0] {
            AndroidGestureOutput::Frame(val) => {
                prop_assert_eq!(val.get("event").and_then(serde_json::Value::as_str), Some("release"));
                prop_assert_eq!(
                    val.get("held_duration_ms").and_then(serde_json::Value::as_u64),
                    Some(delta_ms)
                );
                prop_assert_eq!(
                    val.get("is_click").and_then(serde_json::Value::as_bool),
                    Some(delta_ms < 250)
                );
            }
            AndroidGestureOutput::Refused { .. } => {
                return Err(TestCaseError::fail("expected release frame on matching Up".to_owned()));
            }
        }
    }

    #[test]
    fn drag_move_suppresses_click_and_long_press_and_deduplicates_same_cell(
        pointer_id in any::<u32>(),
        x1 in any::<u16>(),
        y1 in any::<u16>(),
        x2 in any::<u16>(),
        y2 in any::<u16>(),
        down_ms in 0u64..=1_000_000u64,
    ) {
        prop_assume!((x1, y1) != (x2, y2));
        let mut gestures = AndroidGestures::new();

        let _ = gestures.handle(TouchInput::Down {
            pointer_id,
            x: x1,
            y: y1,
            at_ms: down_ms,
        });

        // Same-cell move emits nothing.
        prop_assert!(gestures.handle(TouchInput::Move { pointer_id, x: x1, y: y1 }).is_empty(), "expected the asserted condition to hold");

        // Move to a distinct cell emits drag_move.
        let move_out = gestures.handle(TouchInput::Move { pointer_id, x: x2, y: y2 });
        prop_assert_eq!(move_out.len(), 1);
        match &move_out[0] {
            AndroidGestureOutput::Frame(val) => {
                prop_assert_eq!(
                    val.get("event").and_then(serde_json::Value::as_str),
                    Some("drag_move")
                );
            }
            AndroidGestureOutput::Refused { .. } => {
                return Err(TestCaseError::fail("expected drag_move frame".to_owned()));
            }
        }

        // Long press must not fire once moved.
        prop_assert!(gestures.advance_time(down_ms + 1_000).is_empty());

        // Release even back on the start cell must have is_click == false because it moved.
        let up_out = gestures.handle(TouchInput::Up {
            pointer_id,
            x: x1,
            y: y1,
            at_ms: down_ms + 10,
        });
        prop_assert_eq!(up_out.len(), 1);
        match &up_out[0] {
            AndroidGestureOutput::Frame(val) => {
                prop_assert_eq!(val.get("is_click").and_then(serde_json::Value::as_bool), Some(false));
            }
            AndroidGestureOutput::Refused { .. } => {
                return Err(TestCaseError::fail("expected release frame".to_owned()));
            }
        }
    }

    #[test]
    fn long_press_fires_once_at_500ms_and_disconnect_cancels_open_press(
        pointer_id in any::<u32>(),
        x in any::<u16>(),
        y in any::<u16>(),
        down_ms in 0u64..=1_000_000u64,
        before_delta in 0u64..500u64,
        after_delta in 500u64..=2_000u64,
    ) {
        let mut gestures = AndroidGestures::new();
        let _ = gestures.handle(TouchInput::Down {
            pointer_id,
            x,
            y,
            at_ms: down_ms,
        });

        prop_assert!(gestures.advance_time(down_ms + before_delta).is_empty());

        let lp = gestures.advance_time(down_ms + after_delta);
        prop_assert_eq!(lp.len(), 1);
        match &lp[0] {
            AndroidGestureOutput::Frame(val) => {
                prop_assert_eq!(
                    val.get("event").and_then(serde_json::Value::as_str),
                    Some("long_press")
                );
            }
            AndroidGestureOutput::Refused { .. } => {
                return Err(TestCaseError::fail("expected long_press frame".to_owned()));
            }
        }

        // Advancing further never synthesizes a duplicate long_press.
        prop_assert!(gestures.advance_time(down_ms + after_delta + 500).is_empty());

        // Disconnect closes the open press with a single cancel frame.
        let cancel = gestures.disconnect();
        prop_assert_eq!(cancel.len(), 1);
        match &cancel[0] {
            AndroidGestureOutput::Frame(val) => {
                prop_assert_eq!(val.get("event").and_then(serde_json::Value::as_str), Some("cancel"));
            }
            AndroidGestureOutput::Refused { .. } => {
                return Err(TestCaseError::fail("expected cancel frame on disconnect".to_owned()));
            }
        }
        prop_assert!(gestures.disconnect().is_empty());
    }

    #[test]
    fn unsupported_gestures_and_second_contact_are_refused_by_name(
        p1 in any::<u32>(),
        p2 in any::<u32>(),
        x in any::<u16>(),
        y in any::<u16>(),
        at_ms in 0u64..=1_000_000u64,
    ) {
        let mut gestures = AndroidGestures::new();

        for (input, expected_gesture) in [
            (TouchInput::PinchStart, "pinch"),
            (TouchInput::StylusHover { x, y }, "hover"),
            (TouchInput::SecondaryDown { x, y }, "secondary_press"),
        ] {
            let out = gestures.handle(input);
            prop_assert_eq!(out.len(), 1);
            match &out[0] {
                AndroidGestureOutput::Refused { gesture, reason } => {
                    prop_assert_eq!(*gesture, expected_gesture);
                    prop_assert!(!reason.is_empty());
                }
                AndroidGestureOutput::Frame(_) => {
                    return Err(TestCaseError::fail("expected refusal for unsupported gesture".to_owned()));
                }
            }
        }

        let _ = gestures.handle(TouchInput::Down {
            pointer_id: p1,
            x,
            y,
            at_ms,
        });
        let second = gestures.handle(TouchInput::Down {
            pointer_id: p2,
            x,
            y,
            at_ms,
        });
        prop_assert_eq!(second.len(), 1);
        match &second[0] {
            AndroidGestureOutput::Refused { gesture, reason } => {
                prop_assert_eq!(*gesture, "press");
                prop_assert!(!reason.is_empty());
            }
            AndroidGestureOutput::Frame(_) => {
                return Err(TestCaseError::fail("expected refusal for second simultaneous contact".to_owned()));
            }
        }
    }

    #[test]
    fn stale_up_and_mismatched_pointer_events_are_ignored(
        p1 in any::<u32>(),
        p2 in any::<u32>(),
        x in any::<u16>(),
        y in any::<u16>(),
        down_ms in 10u64..=1_000_000u64,
    ) {
        prop_assume!(p1 != p2);
        let mut gestures = AndroidGestures::new();
        let _ = gestures.handle(TouchInput::Down {
            pointer_id: p1,
            x,
            y,
            at_ms: down_ms,
        });

        // Stale Up with earlier timestamp is ignored.
        prop_assert!(
            gestures
                .handle(TouchInput::Up {
                    pointer_id: p1,
                    x,
                    y,
                    at_ms: down_ms - 1,
                })
                .is_empty()
        , "expected the asserted condition to hold");
        // Non-active pointer Move/Up/Cancel are ignored.
        prop_assert!(
            gestures
                .handle(TouchInput::Move {
                    pointer_id: p2,
                    x: x.wrapping_add(1),
                    y,
                })
                .is_empty()
        , "expected the asserted condition to hold");
        prop_assert!(
            gestures
                .handle(TouchInput::Up {
                    pointer_id: p2,
                    x,
                    y,
                    at_ms: down_ms + 50,
                })
                .is_empty()
        , "expected the asserted condition to hold");
        prop_assert!(gestures.handle(TouchInput::Cancel { pointer_id: p2 }).is_empty(), "expected the asserted condition to hold");

        // Matching Cancel ends the active press cleanly.
        let cancel = gestures.handle(TouchInput::Cancel { pointer_id: p1 });
        prop_assert_eq!(cancel.len(), 1);
        prop_assert!(gestures.disconnect().is_empty());
    }

    #[test]
    fn pan_emits_scroll_frame_with_exact_deltas(
        x in any::<u16>(),
        y in any::<u16>(),
        dx in -10_000i64..=10_000i64,
        dy in -10_000i64..=10_000i64,
    ) {
        let mut gestures = AndroidGestures::new();
        let out = gestures.handle(TouchInput::Pan { x, y, dx, dy });
        prop_assert_eq!(out.len(), 1);
        match &out[0] {
            AndroidGestureOutput::Frame(val) => {
                prop_assert_eq!(val.get("event").and_then(serde_json::Value::as_str), Some("scroll"));
                prop_assert_eq!(val.get("dx").and_then(serde_json::Value::as_i64), Some(dx));
                prop_assert_eq!(val.get("dy").and_then(serde_json::Value::as_i64), Some(dy));
            }
            AndroidGestureOutput::Refused { .. } => {
                return Err(TestCaseError::fail("expected scroll frame for Pan".to_owned()));
            }
        }
    }
}
