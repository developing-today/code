//! Integration tests for `id_android_remote::android_input` (#26044).
//!
//! Covers bounded queue capacity, overflow latch and sorted contact
//! cancellation on drain, multitouch fling-suppression latching and reset,
//! atomic fling validation (negative coords, non-finite velocities, zero-delta
//! velocities, capacity fit), and accessor state invariants.

use id_android_remote::android_input::{
    AndroidInputQueue, MAX_FLING_DELTA, MAX_FLING_SAMPLES, MAX_INPUT_SAMPLES,
};
use id_worlds::world_session::TouchInput;

#[test]
fn empty_queue_defaults_and_accessors() {
    let mut queue = AndroidInputQueue::default();
    assert!(queue.is_empty());
    assert_eq!(queue.len(), 0);
    assert_eq!(queue.active_contacts(), 0);
    assert_eq!(queue.remaining_capacity(), MAX_INPUT_SAMPLES);
    assert!(!queue.is_overflowed());
    assert!(!queue.is_multitouch());
    assert!(queue.can_push_fling());
    assert_eq!(queue.drain().count(), 0);
}

#[test]
fn multitouch_latches_fling_suppression_until_clean_single_contact() {
    let mut queue = AndroidInputQueue::default();
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 1,
        x: 2,
        y: 3,
        at_ms: 10,
    }));
    assert_eq!(queue.active_contacts(), 1);
    assert!(!queue.is_multitouch());
    assert!(!queue.can_push_fling());
    assert!(!queue.push_fling(2, 3, 500.0, 0.0));

    // Second pointer down latches multitouch suppression.
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 2,
        x: 4,
        y: 5,
        at_ms: 20,
    }));
    assert_eq!(queue.active_contacts(), 2);
    assert!(queue.is_multitouch());

    // Lifting both pointers leaves multitouch latched so accidental pinch-release
    // flings are suppressed.
    assert!(queue.push_touch(TouchInput::Up {
        pointer_id: 1,
        x: 2,
        y: 3,
        at_ms: 30,
    }));
    assert!(queue.push_touch(TouchInput::Up {
        pointer_id: 2,
        x: 4,
        y: 5,
        at_ms: 40,
    }));
    assert_eq!(queue.active_contacts(), 0);
    assert!(queue.is_multitouch());
    assert!(!queue.can_push_fling());
    assert!(!queue.push_fling(4, 5, 500.0, 0.0));

    // A fresh single contact clears the multitouch latch.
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
    assert!(queue.push_fling(1, 1, 400.0, -200.0));
}

#[test]
fn push_fling_rejects_invalid_coordinates_velocities_and_pan_via_push_touch() {
    let mut queue = AndroidInputQueue::default();

    // Non-contact Pan samples are rejected by push_touch.
    assert!(!queue.push_touch(TouchInput::Pan {
        x: 1,
        y: 1,
        dx: 5,
        dy: 0,
    }));
    assert!(queue.is_empty());

    // Negative or out-of-u16 coordinates fail atomically.
    assert!(!queue.push_fling(-1, 0, 500.0, 0.0));
    assert!(!queue.push_fling(0, -1, 500.0, 0.0));
    assert!(!queue.push_fling(i32::from(u16::MAX) + 1, 0, 500.0, 0.0));

    // Non-finite or sub-threshold velocities fail without enqueuing samples.
    assert!(!queue.push_fling(1, 1, f64::NAN, 0.0));
    assert!(!queue.push_fling(1, 1, 0.0, f64::INFINITY));
    assert!(!queue.push_fling(1, 1, f64::NEG_INFINITY, 0.0));
    assert!(!queue.push_fling(1, 1, 0.0, 0.0));
    assert!(!queue.push_fling(1, 1, 1.0, -1.0));
    assert!(queue.is_empty());

    // Valid high-velocity fling is clamped to MAX_FLING_DELTA and bounded by MAX_FLING_SAMPLES.
    assert!(queue.push_fling(10, 20, 10_000.0, -10_000.0));
    assert!(queue.len() <= MAX_FLING_SAMPLES);
    for sample in queue.drain() {
        assert!(matches!(
            sample,
            TouchInput::Pan { x: 10, y: 20, dx, dy }
                if dx.abs() <= MAX_FLING_DELTA && dy.abs() <= MAX_FLING_DELTA
        ));
    }
}

#[test]
fn overflow_latches_and_drain_appends_sorted_cancellations_for_open_contacts() {
    let mut queue = AndroidInputQueue::default();

    // Open two contacts out of pointer_id order: 9 then 4.
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 9,
        x: 0,
        y: 0,
        at_ms: 0,
    }));
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 4,
        x: 1,
        y: 1,
        at_ms: 1,
    }));
    assert_eq!(queue.active_contacts(), 2);

    // Fill remaining slots with Move samples.
    let moves_to_fill = MAX_INPUT_SAMPLES - 2;
    for step in 0..moves_to_fill {
        assert!(queue.push_touch(TouchInput::Move {
            pointer_id: 9,
            x: (step % 100) as u16,
            y: 0,
        }));
    }
    assert_eq!(queue.len(), MAX_INPUT_SAMPLES);
    assert_eq!(queue.remaining_capacity(), 0);
    assert!(!queue.is_overflowed());

    // Next push trips overflow latch; subsequent pushes are refused until drain.
    assert!(!queue.push_touch(TouchInput::Move {
        pointer_id: 9,
        x: 1,
        y: 1,
    }));
    assert!(queue.is_overflowed());
    assert!(queue.is_multitouch());
    assert!(!queue.can_push_fling());
    assert!(!queue.push_touch(TouchInput::Cancel { pointer_id: 9 }));

    let drained: Vec<TouchInput> = queue.drain().collect();
    assert_eq!(drained.len(), MAX_INPUT_SAMPLES + 2);
    assert_eq!(
        drained[MAX_INPUT_SAMPLES],
        TouchInput::Cancel { pointer_id: 4 }
    );
    assert_eq!(
        drained[MAX_INPUT_SAMPLES + 1],
        TouchInput::Cancel { pointer_id: 9 }
    );

    // Overflow and open contacts are cleared by drain.
    assert!(!queue.is_overflowed());
    assert_eq!(queue.active_contacts(), 0);
    assert!(queue.is_empty());
    assert_eq!(queue.remaining_capacity(), MAX_INPUT_SAMPLES);
}
