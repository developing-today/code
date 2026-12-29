//! Integration tests for `id_android_remote::android_input` covering bounded
//! queue capacity, overflow contact cancellation on drain, multitouch fling
//! suppression, invalid coordinate/velocity rejection, and finite fling decay.
//!
//! Refs #26044.

use id_android_remote::android_input::{
    AndroidInputQueue, MAX_FLING_DELTA, MAX_FLING_SAMPLES, MAX_INPUT_SAMPLES,
};
use id_worlds::world_session::TouchInput;

#[test]
fn queue_tracks_contacts_capacity_and_fling_eligibility() {
    let mut queue = AndroidInputQueue::default();
    assert!(queue.is_empty());
    assert_eq!(queue.len(), 0);
    assert_eq!(queue.active_contacts(), 0);
    assert_eq!(queue.remaining_capacity(), MAX_INPUT_SAMPLES);
    assert!(!queue.is_overflowed());
    assert!(!queue.is_multitouch());
    assert!(queue.can_push_fling());

    // Pressing one contact disables fling until released.
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 1,
        x: 10,
        y: 20,
        at_ms: 100,
    }));
    assert_eq!(queue.len(), 1);
    assert_eq!(queue.active_contacts(), 1);
    assert_eq!(queue.remaining_capacity(), MAX_INPUT_SAMPLES - 1);
    assert!(!queue.can_push_fling());
    assert!(!queue.push_fling(10, 20, 400.0, 0.0));

    // Releasing the contact restores fling eligibility.
    assert!(queue.push_touch(TouchInput::Up {
        pointer_id: 1,
        x: 10,
        y: 20,
        at_ms: 150,
    }));
    assert_eq!(queue.active_contacts(), 0);
    assert!(queue.can_push_fling());

    // Negative coordinates, NaN, infinity, and zero velocity flings are rejected.
    assert!(!queue.push_fling(-1, 0, 500.0, 0.0));
    assert!(!queue.push_fling(0, -1, 500.0, 0.0));
    assert!(!queue.push_fling(0, 0, f64::NAN, 0.0));
    assert!(!queue.push_fling(0, 0, f64::INFINITY, 0.0));
    assert!(!queue.push_fling(0, 0, 0.0, 0.0));

    // Valid finite fling appends bounded Pan samples.
    assert!(queue.push_fling(4, 6, 1_500.0, -750.0));
    let drained: Vec<TouchInput> = queue.drain().collect();
    assert!(drained.len() > 2);
    assert!(drained.len() <= 2 + MAX_FLING_SAMPLES);
    for sample in drained.iter().skip(2) {
        assert!(matches!(
            sample,
            TouchInput::Pan { x: 4, y: 6, dx, dy }
                if dx.abs() <= MAX_FLING_DELTA && dy.abs() <= MAX_FLING_DELTA
        ));
    }
    assert!(queue.is_empty());
}

#[test]
fn multitouch_latches_fling_suppression_until_next_clean_press() {
    let mut queue = AndroidInputQueue::default();

    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 0,
        x: 0,
        y: 0,
        at_ms: 10,
    }));
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 1,
        x: 5,
        y: 5,
        at_ms: 12,
    }));
    assert!(queue.is_multitouch());
    assert_eq!(queue.active_contacts(), 2);

    assert!(queue.push_touch(TouchInput::Up {
        pointer_id: 1,
        x: 5,
        y: 5,
        at_ms: 20,
    }));
    assert!(queue.push_touch(TouchInput::Up {
        pointer_id: 0,
        x: 0,
        y: 0,
        at_ms: 25,
    }));
    assert_eq!(queue.active_contacts(), 0);
    // Multitouch flag stays latched so trailing gesture fling is suppressed.
    assert!(queue.is_multitouch());
    assert!(!queue.can_push_fling());
    assert!(!queue.push_fling(0, 0, 800.0, 0.0));

    // A fresh single-contact press clears the multitouch latch.
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 2,
        x: 1,
        y: 1,
        at_ms: 40,
    }));
    assert!(!queue.is_multitouch());
    assert!(queue.push_touch(TouchInput::Up {
        pointer_id: 2,
        x: 1,
        y: 1,
        at_ms: 50,
    }));
    assert!(queue.can_push_fling());
}

#[test]
fn overflow_refuses_further_samples_and_cancels_open_contacts_in_order_on_drain() {
    let mut queue = AndroidInputQueue::default();

    // Open two contacts in reverse pointer ID order.
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 9,
        x: 1,
        y: 1,
        at_ms: 1,
    }));
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 3,
        x: 2,
        y: 2,
        at_ms: 2,
    }));

    // Fill remaining sample capacity with Move events.
    while queue.remaining_capacity() > 0 {
        assert!(queue.push_touch(TouchInput::Move {
            pointer_id: 3,
            x: 2,
            y: 3,
        }));
    }
    assert_eq!(queue.len(), MAX_INPUT_SAMPLES);
    assert!(!queue.is_overflowed());

    // Next sample triggers overflow latch and is refused.
    assert!(!queue.push_touch(TouchInput::Move {
        pointer_id: 3,
        x: 2,
        y: 4,
    }));
    assert!(queue.is_overflowed());
    assert!(queue.is_multitouch());

    // Drain yields all queued samples followed by deterministic sorted Cancel events.
    let drained: Vec<TouchInput> = queue.drain().collect();
    assert_eq!(drained.len(), MAX_INPUT_SAMPLES + 2);
    assert_eq!(
        drained[MAX_INPUT_SAMPLES],
        TouchInput::Cancel { pointer_id: 3 }
    );
    assert_eq!(
        drained[MAX_INPUT_SAMPLES + 1],
        TouchInput::Cancel { pointer_id: 9 }
    );
    assert!(!queue.is_overflowed());
    assert_eq!(queue.active_contacts(), 0);
}
