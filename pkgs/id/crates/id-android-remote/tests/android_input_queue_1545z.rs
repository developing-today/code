//! Integration tests for [`AndroidInputQueue`] capacity, multitouch latching,
//! finite fling admission, and overflow cancellation semantics.

use id_android_remote::android_input::{
    AndroidInputQueue, MAX_FLING_DELTA, MAX_FLING_SAMPLES, MAX_INPUT_SAMPLES,
};
use id_worlds::world_session::TouchInput;

#[test]
fn empty_queue_defaults_and_capacity_tracking() {
    let mut queue = AndroidInputQueue::default();
    assert!(queue.is_empty());
    assert_eq!(queue.len(), 0);
    assert_eq!(queue.remaining_capacity(), MAX_INPUT_SAMPLES);
    assert_eq!(queue.active_contacts(), 0);
    assert!(!queue.is_multitouch());
    assert!(!queue.is_overflowed());
    assert!(queue.can_push_fling());

    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 7,
        x: 3,
        y: 4,
        at_ms: 10,
    }));
    assert!(!queue.is_empty());
    assert_eq!(queue.len(), 1);
    assert_eq!(queue.remaining_capacity(), MAX_INPUT_SAMPLES - 1);
    assert_eq!(queue.active_contacts(), 1);
    assert!(!queue.can_push_fling());

    assert!(queue.push_touch(TouchInput::Up {
        pointer_id: 7,
        x: 3,
        y: 4,
        at_ms: 20,
    }));
    assert_eq!(queue.len(), 2);
    assert_eq!(queue.active_contacts(), 0);
    assert!(queue.can_push_fling());

    let drained: Vec<TouchInput> = queue.drain().collect();
    assert_eq!(drained.len(), 2);
    assert!(queue.is_empty());
    assert_eq!(queue.remaining_capacity(), MAX_INPUT_SAMPLES);
}

#[test]
fn push_fling_rejects_invalid_coords_non_finite_and_zero_velocity() {
    let mut queue = AndroidInputQueue::default();

    assert!(!queue.push_fling(-1, 0, 500.0, 0.0));
    assert!(!queue.push_fling(0, -1, 500.0, 0.0));
    assert!(!queue.push_fling(0, 0, f64::NAN, 100.0));
    assert!(!queue.push_fling(0, 0, f64::INFINITY, 0.0));
    assert!(!queue.push_fling(0, 0, 0.0, f64::NEG_INFINITY));
    assert!(!queue.push_fling(0, 0, 0.0, 0.0));
    assert!(queue.is_empty());

    assert!(queue.push_fling(2, 5, 2500.0, -2500.0));
    let samples: Vec<TouchInput> = queue.drain().collect();
    assert!(!samples.is_empty());
    assert!(samples.len() <= MAX_FLING_SAMPLES);
    for sample in samples {
        assert!(matches!(
            sample,
            TouchInput::Pan { x: 2, y: 5, dx, dy }
                if dx.abs() <= MAX_FLING_DELTA && dy.abs() <= MAX_FLING_DELTA
        ));
    }
}

#[test]
fn multitouch_latches_fling_suppression_until_clean_single_contact() {
    let mut queue = AndroidInputQueue::default();

    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 1,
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
    assert!(queue.is_multitouch());
    assert_eq!(queue.active_contacts(), 2);

    assert!(queue.push_touch(TouchInput::Up {
        pointer_id: 2,
        x: 1,
        y: 1,
        at_ms: 3,
    }));
    assert!(queue.push_touch(TouchInput::Up {
        pointer_id: 1,
        x: 0,
        y: 0,
        at_ms: 4,
    }));
    assert_eq!(queue.active_contacts(), 0);
    // Multitouch remains latched until a fresh single-contact press clears it.
    assert!(queue.is_multitouch());
    assert!(!queue.can_push_fling());
    assert!(!queue.push_fling(0, 0, 800.0, 0.0));

    // A clean single-contact down/up resets the multitouch latch.
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 3,
        x: 2,
        y: 2,
        at_ms: 5,
    }));
    assert!(!queue.is_multitouch());
    assert!(queue.push_touch(TouchInput::Up {
        pointer_id: 3,
        x: 2,
        y: 2,
        at_ms: 6,
    }));
    assert!(queue.can_push_fling());
    assert!(queue.push_fling(2, 2, 800.0, 0.0));
}

#[test]
fn overflow_latches_refusal_and_emits_sorted_cancellations_on_drain() {
    let mut queue = AndroidInputQueue::default();

    // Register two open contacts in reverse pointer order to verify sorted cancellation.
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 9,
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

    // Fill the remaining slots up to MAX_INPUT_SAMPLES.
    for step in 2..MAX_INPUT_SAMPLES {
        assert!(queue.push_touch(TouchInput::Move {
            pointer_id: 9,
            x: (step % 16) as u16,
            y: 0,
        }));
    }
    assert_eq!(queue.remaining_capacity(), 0);
    assert!(!queue.is_overflowed());

    // One more touch triggers overflow latching.
    assert!(!queue.push_touch(TouchInput::Move {
        pointer_id: 9,
        x: 0,
        y: 0,
    }));
    assert!(queue.is_overflowed());
    assert!(queue.is_multitouch());
    assert!(!queue.can_push_fling());

    let drained: Vec<TouchInput> = queue.drain().collect();
    assert_eq!(drained.len(), MAX_INPUT_SAMPLES + 2);
    assert_eq!(
        drained[MAX_INPUT_SAMPLES],
        TouchInput::Cancel { pointer_id: 2 }
    );
    assert_eq!(
        drained[MAX_INPUT_SAMPLES + 1],
        TouchInput::Cancel { pointer_id: 9 }
    );
    assert!(!queue.is_overflowed());
    assert_eq!(queue.active_contacts(), 0);
    assert!(queue.is_empty());
}
