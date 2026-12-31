//! Integration tests for `id_android_remote::android_input` bounded JNI
//! touch/fling queue invariants, multitouch latching, and overflow cancellation.
//!
//! Refs #26042.

use id_android_remote::android_input::{
    AndroidInputQueue, MAX_FLING_DELTA, MAX_FLING_SAMPLES, MAX_INPUT_SAMPLES,
};
use id_worlds::world_session::TouchInput;

#[test]
fn single_contact_lifecycle_tracks_active_contacts_capacity_and_fling_readiness() {
    let mut queue = AndroidInputQueue::default();
    assert!(queue.is_empty());
    assert_eq!(queue.len(), 0);
    assert_eq!(queue.remaining_capacity(), MAX_INPUT_SAMPLES);
    assert_eq!(queue.active_contacts(), 0);
    assert!(!queue.is_multitouch());
    assert!(!queue.is_overflowed());
    assert!(queue.can_push_fling());

    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 1,
        x: 3,
        y: 4,
        at_ms: 10,
    }));
    assert_eq!(queue.len(), 1);
    assert_eq!(queue.remaining_capacity(), MAX_INPUT_SAMPLES - 1);
    assert_eq!(queue.active_contacts(), 1);
    assert!(!queue.can_push_fling());

    assert!(queue.push_touch(TouchInput::Move {
        pointer_id: 1,
        x: 5,
        y: 6,
    }));
    assert!(queue.push_touch(TouchInput::Up {
        pointer_id: 1,
        x: 5,
        y: 6,
        at_ms: 50,
    }));
    assert_eq!(queue.active_contacts(), 0);
    assert!(queue.can_push_fling());

    let drained: Vec<_> = queue.drain().collect();
    assert_eq!(drained.len(), 3);
    assert!(matches!(drained[0], TouchInput::Down { pointer_id: 1, .. }));
    assert!(matches!(drained[1], TouchInput::Move { pointer_id: 1, .. }));
    assert!(matches!(drained[2], TouchInput::Up { pointer_id: 1, .. }));
    assert!(queue.is_empty());
    assert_eq!(queue.remaining_capacity(), MAX_INPUT_SAMPLES);
}

#[test]
fn multitouch_latches_fling_suppression_until_next_clean_single_contact() {
    let mut queue = AndroidInputQueue::default();
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 0,
        x: 1,
        y: 1,
        at_ms: 100,
    }));
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 1,
        x: 2,
        y: 2,
        at_ms: 105,
    }));
    assert!(queue.is_multitouch());
    assert_eq!(queue.active_contacts(), 2);

    assert!(queue.push_touch(TouchInput::Up {
        pointer_id: 1,
        x: 2,
        y: 2,
        at_ms: 120,
    }));
    assert!(queue.push_touch(TouchInput::Up {
        pointer_id: 0,
        x: 1,
        y: 1,
        at_ms: 125,
    }));
    assert_eq!(queue.active_contacts(), 0);
    // Multitouch remains latched even after all pointers lift.
    assert!(queue.is_multitouch());
    assert!(!queue.can_push_fling());
    assert!(!queue.push_fling(1, 1, 800.0, 0.0));

    // A fresh single-contact Down clears the multitouch latch.
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 2,
        x: 4,
        y: 4,
        at_ms: 200,
    }));
    assert!(!queue.is_multitouch());
    assert!(queue.push_touch(TouchInput::Up {
        pointer_id: 2,
        x: 4,
        y: 4,
        at_ms: 220,
    }));
    assert!(queue.can_push_fling());
    assert!(queue.push_fling(4, 4, 800.0, 0.0));
}

#[test]
fn push_fling_rejects_invalid_coords_nonfinite_velocities_and_tiny_velocities() {
    let mut queue = AndroidInputQueue::default();

    assert!(!queue.push_fling(-1, 0, 500.0, 0.0));
    assert!(!queue.push_fling(0, -1, 500.0, 0.0));
    assert!(!queue.push_fling(i32::from(u16::MAX) + 1, 0, 500.0, 0.0));
    assert!(!queue.push_fling(0, 0, f64::NAN, 100.0));
    assert!(!queue.push_fling(0, 0, f64::INFINITY, 0.0));
    assert!(!queue.push_fling(0, 0, 0.0, f64::NEG_INFINITY));
    assert!(!queue.push_fling(0, 0, 0.0, 0.0));
    assert!(!queue.push_fling(0, 0, 1.0, -1.0));
    assert!(queue.is_empty());

    assert!(queue.push_fling(10, 20, 5000.0, -5000.0));
    let batch: Vec<_> = queue.drain().collect();
    assert!(!batch.is_empty());
    assert!(batch.len() <= MAX_FLING_SAMPLES);
    for sample in batch {
        match sample {
            TouchInput::Pan { x, y, dx, dy } => {
                assert_eq!((x, y), (10, 20));
                assert!(dx.abs() <= MAX_FLING_DELTA);
                assert!(dy.abs() <= MAX_FLING_DELTA);
            }
            other => assert!(false, "expected Pan sample, got {other:?}"),
        }
    }
}

#[test]
fn overflow_latches_and_drain_appends_sorted_cancellations_for_open_contacts() {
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
    for idx in 2..MAX_INPUT_SAMPLES {
        assert!(queue.push_touch(TouchInput::Move {
            pointer_id: 7,
            x: (idx % 100) as u16,
            y: 0,
        }));
    }
    assert_eq!(queue.len(), MAX_INPUT_SAMPLES);
    assert_eq!(queue.remaining_capacity(), 0);

    // Next sample overflows and latches cancellation.
    assert!(!queue.push_touch(TouchInput::Move {
        pointer_id: 7,
        x: 9,
        y: 9,
    }));
    assert!(queue.is_overflowed());
    assert!(!queue.can_push_fling());
    assert!(!queue.push_fling(0, 0, 500.0, 0.0));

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
}

#[test]
fn push_touch_rejects_pan_variant_and_atomic_fling_capacity_guard() {
    let mut queue = AndroidInputQueue::default();
    assert!(!queue.push_touch(TouchInput::Pan {
        x: 1,
        y: 2,
        dx: 3,
        dy: 4,
    }));
    assert!(queue.is_empty());

    // Leave only 1 free slot, then request a multi-sample fling that cannot fit atomically.
    for _ in 0..(MAX_INPUT_SAMPLES - 1) {
        assert!(queue.push_touch(TouchInput::Move {
            pointer_id: 0,
            x: 0,
            y: 0,
        }));
    }
    assert_eq!(queue.remaining_capacity(), 1);
    assert!(!queue.push_fling(0, 0, 1000.0, 0.0));
    assert_eq!(queue.len(), MAX_INPUT_SAMPLES - 1);
    assert!(!queue.is_overflowed());
}
