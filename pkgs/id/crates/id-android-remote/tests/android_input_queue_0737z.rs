//! Regression tests for `AndroidInputQueue` capacity, multitouch fling
//! suppression, overflow cancellation, and finite fling clamping.

use id_android_remote::android_input::{
    AndroidInputQueue, MAX_FLING_DELTA, MAX_FLING_SAMPLES, MAX_INPUT_SAMPLES,
};
use id_worlds::world_session::TouchInput;

#[test]
fn empty_queue_reports_full_capacity_and_accepts_finite_fling() {
    let mut queue = AndroidInputQueue::default();
    assert!(queue.is_empty());
    assert_eq!(queue.len(), 0);
    assert_eq!(queue.remaining_capacity(), MAX_INPUT_SAMPLES);
    assert_eq!(queue.active_contacts(), 0);
    assert!(!queue.is_overflowed());
    assert!(!queue.is_multitouch());
    assert!(queue.can_push_fling());

    // Negative coordinates or non-finite velocities are rejected without mutating state.
    assert!(!queue.push_fling(-1, 0, 500.0, 0.0));
    assert!(!queue.push_fling(0, -1, 500.0, 0.0));
    assert!(!queue.push_fling(2, 2, f64::NAN, 0.0));
    assert!(!queue.push_fling(2, 2, 0.0, f64::INFINITY));
    assert!(queue.is_empty());

    assert!(queue.push_fling(10, 20, 1500.0, -750.0));
    let drained: Vec<TouchInput> = queue.drain().collect();
    assert!(!drained.is_empty());
    assert!(drained.len() <= MAX_FLING_SAMPLES);
    for sample in drained {
        assert!(matches!(
            sample,
            TouchInput::Pan { x: 10, y: 20, dx, dy }
                if dx.abs() <= MAX_FLING_DELTA && dy.abs() <= MAX_FLING_DELTA
        ));
    }
    assert!(queue.is_empty());
}

#[test]
fn multitouch_latches_fling_suppression_until_clean_single_contact() {
    let mut queue = AndroidInputQueue::default();
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 1,
        x: 4,
        y: 8,
        at_ms: 10,
    }));
    assert_eq!(queue.active_contacts(), 1);
    assert!(!queue.is_multitouch());
    assert!(!queue.can_push_fling());

    // Second pointer latches multitouch suppression.
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 2,
        x: 12,
        y: 16,
        at_ms: 20,
    }));
    assert_eq!(queue.active_contacts(), 2);
    assert!(queue.is_multitouch());

    assert!(queue.push_touch(TouchInput::Up {
        pointer_id: 2,
        x: 12,
        y: 16,
        at_ms: 30,
    }));
    assert!(queue.push_touch(TouchInput::Up {
        pointer_id: 1,
        x: 4,
        y: 8,
        at_ms: 40,
    }));
    assert_eq!(queue.active_contacts(), 0);
    // Multitouch remains latched until a new clean single-contact press.
    assert!(queue.is_multitouch());
    assert!(!queue.can_push_fling());
    assert!(!queue.push_fling(4, 8, 400.0, 0.0));

    // Clean single press + release resets multitouch latch.
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 3,
        x: 1,
        y: 1,
        at_ms: 50,
    }));
    assert!(!queue.is_multitouch());
    assert!(queue.push_touch(TouchInput::Up {
        pointer_id: 3,
        x: 1,
        y: 1,
        at_ms: 60,
    }));
    assert!(queue.can_push_fling());
}

#[test]
fn overflow_latches_and_emits_sorted_cancellations_on_drain() {
    let mut queue = AndroidInputQueue::default();
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 7,
        x: 0,
        y: 0,
        at_ms: 1,
    }));
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 2,
        x: 1,
        y: 1,
        at_ms: 2,
    }));

    // Fill remaining capacity with move samples.
    let remaining = queue.remaining_capacity();
    for step in 0..remaining {
        assert!(queue.push_touch(TouchInput::Move {
            pointer_id: 7,
            x: 0,
            y: 0,
            at_ms: u64::try_from(step).unwrap_or(0) + 3,
        }));
    }
    assert_eq!(queue.remaining_capacity(), 0);
    assert!(!queue.is_overflowed());

    // Next push trips overflow and refuses further input until drain.
    assert!(!queue.push_touch(TouchInput::Move {
        pointer_id: 7,
        x: 0,
        y: 0,
        at_ms: 999,
    }));
    assert!(queue.is_overflowed());
    assert!(!queue.can_push_fling());

    let drained: Vec<TouchInput> = queue.drain().collect();
    assert_eq!(drained.len(), MAX_INPUT_SAMPLES + 2);
    assert_eq!(
        drained[MAX_INPUT_SAMPLES],
        TouchInput::Cancel { pointer_id: 2 }
    );
    assert_eq!(
        drained[MAX_INPUT_SAMPLES + 1],
        TouchInput::Cancel { pointer_id: 7 }
    );
    assert!(!queue.is_overflowed());
    assert_eq!(queue.active_contacts(), 0);
}
