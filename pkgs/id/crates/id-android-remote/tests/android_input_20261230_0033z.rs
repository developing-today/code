//! Integration tests for `id_android_remote::android_input::AndroidInputQueue`
//! covering finite fling generation bounds, invalid coordinate/velocity refusal,
//! multitouch fling suppression, and overflow contact cancellation.
//!
//! Refs #1831, Refs #29664.

use id_android_remote::android_input::{
    AndroidInputQueue, MAX_FLING_DELTA, MAX_FLING_SAMPLES, MAX_INPUT_SAMPLES,
};
use id_worlds::world_session::TouchInput;

#[test]
fn push_fling_clamps_velocity_bounds_samples_and_rejects_invalid_inputs() {
    let mut queue = AndroidInputQueue::default();
    assert!(queue.is_empty());
    assert_eq!(queue.remaining_capacity(), MAX_INPUT_SAMPLES);
    assert!(queue.can_push_fling());

    // Negative coordinates, out-of-u16 coordinates, non-finite velocities, and zero velocity are refused.
    assert!(!queue.push_fling(-1, 10, 500.0, 0.0));
    assert!(!queue.push_fling(10, -1, 500.0, 0.0));
    assert!(!queue.push_fling(i32::from(u16::MAX) + 1, 0, 500.0, 0.0));
    assert!(!queue.push_fling(10, 10, f64::NAN, 0.0));
    assert!(!queue.push_fling(10, 10, f64::INFINITY, 0.0));
    assert!(!queue.push_fling(10, 10, 0.0, f64::NEG_INFINITY));
    assert!(!queue.push_fling(10, 10, 0.0, 0.0));
    assert!(queue.is_empty());

    // Extreme velocity is clamped to +/-2000 cells/s -> max delta 32 cells per 16ms step.
    assert!(queue.push_fling(4, 8, 99_999.0, -99_999.0));
    let samples: Vec<TouchInput> = queue.drain().collect();
    assert!(!samples.is_empty());
    assert!(samples.len() <= MAX_FLING_SAMPLES);
    for sample in samples {
        match sample {
            TouchInput::Pan { x, y, dx, dy } => {
                assert_eq!((x, y), (4, 8));
                assert!(dx.abs() <= MAX_FLING_DELTA);
                assert!(dy.abs() <= MAX_FLING_DELTA);
            }
            _ => assert!(false, "push_fling must only emit TouchInput::Pan samples"),
        }
    }
}

#[test]
fn multitouch_latches_fling_suppression_until_next_clean_single_contact() {
    let mut queue = AndroidInputQueue::default();

    // First finger down: active_contacts == 1, not multitouch, fling blocked while contact open.
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 1,
        x: 5,
        y: 5,
        at_ms: 10,
    }));
    assert_eq!(queue.active_contacts(), 1);
    assert!(!queue.is_multitouch());
    assert!(!queue.can_push_fling());

    // Second finger down while first is active latches multitouch.
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 2,
        x: 9,
        y: 9,
        at_ms: 20,
    }));
    assert_eq!(queue.active_contacts(), 2);
    assert!(queue.is_multitouch());

    // Releasing both contacts leaves multitouch latched, so fling is still refused.
    assert!(queue.push_touch(TouchInput::Up {
        pointer_id: 1,
        x: 5,
        y: 5,
        at_ms: 30,
    }));
    assert!(queue.push_touch(TouchInput::Up {
        pointer_id: 2,
        x: 9,
        y: 9,
        at_ms: 40,
    }));
    assert_eq!(queue.active_contacts(), 0);
    assert!(queue.is_multitouch());
    assert!(!queue.can_push_fling());
    assert!(!queue.push_fling(5, 5, 400.0, 0.0));

    // A fresh single-contact Down/Up resets multitouch and re-enables fling.
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 3,
        x: 5,
        y: 5,
        at_ms: 50,
    }));
    assert!(!queue.is_multitouch());
    assert!(queue.push_touch(TouchInput::Up {
        pointer_id: 3,
        x: 5,
        y: 5,
        at_ms: 60,
    }));
    assert!(queue.can_push_fling());
    assert!(queue.push_fling(5, 5, 400.0, 0.0));
}

#[test]
fn overflow_latches_and_appends_cancel_for_open_contacts_on_drain() {
    let mut queue = AndroidInputQueue::default();

    // Pointer 7 stays open; fill queue up to MAX_INPUT_SAMPLES.
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 7,
        x: 1,
        y: 2,
        at_ms: 1,
    }));
    while queue.len() < MAX_INPUT_SAMPLES {
        assert!(queue.push_touch(TouchInput::Move {
            pointer_id: 7,
            x: 1,
            y: 3,
            at_ms: 2,
        }));
    }
    assert_eq!(queue.remaining_capacity(), 0);
    assert!(!queue.is_overflowed());

    // Next sample triggers overflow latch and is refused.
    assert!(!queue.push_touch(TouchInput::Move {
        pointer_id: 7,
        x: 1,
        y: 4,
        at_ms: 3,
    }));
    assert!(queue.is_overflowed());
    assert!(queue.is_multitouch());
    assert!(!queue.can_push_fling());

    // Drain yields all queued samples plus a synthesized Cancel for open pointer 7.
    let drained: Vec<TouchInput> = queue.drain().collect();
    assert_eq!(drained.len(), MAX_INPUT_SAMPLES + 1);
    assert_eq!(drained.last(), Some(&TouchInput::Cancel { pointer_id: 7 }));
    assert!(queue.is_empty());
    assert!(!queue.is_overflowed());
    assert_eq!(queue.active_contacts(), 0);
}
