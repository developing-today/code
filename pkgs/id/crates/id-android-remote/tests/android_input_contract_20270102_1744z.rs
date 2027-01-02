//! Contract tests for `id_android_remote::android_input::AndroidInputQueue`
//! (#26042, #1831).
//!
//! Verifies bounded queue constants, introspection accessors, non-contact
//! sample rejection, atomic fling bounds, multitouch latch and clean
//! single-contact recovery, and overflow cancellation ordering on drain.

use id_android_remote::android_input::{
    AndroidInputQueue, MAX_FLING_DELTA, MAX_FLING_SAMPLES, MAX_INPUT_SAMPLES,
};
use id_worlds::world_session::TouchInput;

#[test]
fn queue_constants_and_initial_introspection_match_contract() {
    assert_eq!(MAX_INPUT_SAMPLES, 256);
    assert_eq!(MAX_FLING_SAMPLES, 32);
    assert_eq!(MAX_FLING_DELTA, 32);

    let queue = AndroidInputQueue::default();
    assert!(queue.is_empty());
    assert_eq!(queue.len(), 0);
    assert!(!queue.is_overflowed());
    assert_eq!(queue.active_contacts(), 0);
    assert_eq!(queue.remaining_capacity(), MAX_INPUT_SAMPLES);
    assert!(!queue.is_multitouch());
    assert!(queue.can_push_fling());
}

#[test]
fn push_touch_rejects_non_contact_samples_and_tracks_multitouch_latch() {
    let mut queue = AndroidInputQueue::default();
    assert!(!queue.push_touch(TouchInput::PinchStart));
    assert!(!queue.push_touch(TouchInput::Pan {
        x: 1,
        y: 1,
        dx: 2,
        dy: -1,
    }));
    assert!(queue.is_empty());

    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 0,
        x: 4,
        y: 5,
        at_ms: 10,
    }));
    assert_eq!(queue.active_contacts(), 1);
    assert!(!queue.is_multitouch());
    assert!(!queue.can_push_fling());
    assert!(!queue.push_fling(4, 5, 500.0, 0.0));

    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 1,
        x: 6,
        y: 5,
        at_ms: 20,
    }));
    assert_eq!(queue.active_contacts(), 2);
    assert!(queue.is_multitouch());

    assert!(queue.push_touch(TouchInput::Up {
        pointer_id: 1,
        x: 6,
        y: 5,
        at_ms: 30,
    }));
    assert!(queue.push_touch(TouchInput::Up {
        pointer_id: 0,
        x: 4,
        y: 5,
        at_ms: 40,
    }));
    assert_eq!(queue.active_contacts(), 0);
    assert!(queue.is_multitouch());
    assert!(!queue.can_push_fling());
    assert!(!queue.push_fling(4, 5, 500.0, 0.0));

    queue.drain().for_each(drop);
    assert!(queue.is_empty());
    assert!(queue.is_multitouch());

    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 2,
        x: 1,
        y: 1,
        at_ms: 50,
    }));
    assert!(!queue.is_multitouch());
    assert!(queue.push_touch(TouchInput::Cancel { pointer_id: 2 }));
    assert_eq!(queue.active_contacts(), 0);
    assert!(queue.can_push_fling());
    assert!(queue.push_fling(1, 1, 500.0, -250.0));
}

#[test]
fn push_fling_rejects_invalid_inputs_and_enforces_atomic_capacity() {
    let mut queue = AndroidInputQueue::default();

    for (x, y, vx, vy) in [
        (-1, 0, 400.0, 0.0),
        (0, -1, 400.0, 0.0),
        (65536, 0, 400.0, 0.0),
        (0, 65536, 400.0, 0.0),
        (1, 1, f64::NAN, 0.0),
        (1, 1, 0.0, f64::INFINITY),
        (1, 1, f64::NEG_INFINITY, 0.0),
        (1, 1, 0.0, 0.0),
        (1, 1, 10.0, -10.0),
    ] {
        assert!(!queue.push_fling(x, y, vx, vy));
        assert!(queue.is_empty());
    }

    assert!(queue.push_fling(3, 7, 5000.0, -5000.0));
    let batch_len = queue.len();
    assert!(batch_len > 0 && batch_len <= MAX_FLING_SAMPLES);
    let first_batch: Vec<_> = queue.drain().collect();
    assert_eq!(first_batch.len(), batch_len);
    for sample in first_batch {
        match sample {
            TouchInput::Pan { x, y, dx, dy } => {
                assert_eq!((x, y), (3, 7));
                assert!(dx.abs() <= MAX_FLING_DELTA);
                assert!(dy.abs() <= MAX_FLING_DELTA);
                assert_ne!((dx, dy), (0, 0));
            }
            other => {
                assert!(
                    matches!(other, TouchInput::Pan { .. }),
                    "unexpected sample: {other:?}"
                );
            }
        }
    }

    let mut batches = 0usize;
    while queue.push_fling(0, 0, 2000.0, 0.0) {
        batches += 1;
        assert!(queue.len() <= MAX_INPUT_SAMPLES);
    }
    assert!(batches > 0);
    assert_eq!(queue.len(), batches * batch_len);
    assert_eq!(queue.remaining_capacity(), MAX_INPUT_SAMPLES - queue.len());
}

#[test]
fn overflow_latches_and_drains_sorted_cancellations_for_open_contacts() {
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
    for _ in 2..MAX_INPUT_SAMPLES {
        assert!(queue.push_touch(TouchInput::Move {
            pointer_id: 7,
            x: 2,
            y: 2,
        }));
    }
    assert_eq!(queue.remaining_capacity(), 0);
    assert!(!queue.is_overflowed());

    assert!(!queue.push_touch(TouchInput::Move {
        pointer_id: 7,
        x: 3,
        y: 3,
    }));
    assert!(queue.is_overflowed());
    assert!(queue.is_multitouch());
    assert!(!queue.can_push_fling());

    let drained: Vec<_> = queue.drain().collect();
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
    assert_eq!(queue.remaining_capacity(), MAX_INPUT_SAMPLES);
}
