//! Integration contract tests for `id_android_remote::android_input` (Refs #1831).
//!
//! Covers bounded queue capacity, overflow cancellation of active contacts,
//! multitouch fling suppression, non-finite velocity rejection, and helper
//! accessors shared between JNI and transport tests.

use id_android_remote::android_input::{
    AndroidInputQueue, MAX_FLING_DELTA, MAX_FLING_SAMPLES, MAX_INPUT_SAMPLES,
};
use id_worlds::world_session::TouchInput;

#[test]
fn empty_queue_reports_full_capacity_and_accepts_fling() {
    let queue = AndroidInputQueue::default();
    assert!(queue.is_empty());
    assert_eq!(queue.len(), 0);
    assert_eq!(queue.active_contacts(), 0);
    assert_eq!(queue.remaining_capacity(), MAX_INPUT_SAMPLES);
    assert!(!queue.is_overflowed());
    assert!(!queue.is_multitouch());
    assert!(queue.can_push_fling());
}

#[test]
fn fling_rejects_negative_coords_and_non_finite_velocities() {
    let mut queue = AndroidInputQueue::default();
    assert!(!queue.push_fling(-1, 0, 500.0, 0.0));
    assert!(!queue.push_fling(0, -1, 0.0, 500.0));
    assert!(!queue.push_fling(0, 0, f64::NAN, 100.0));
    assert!(!queue.push_fling(0, 0, f64::INFINITY, 0.0));
    assert!(!queue.push_fling(0, 0, 0.0, f64::NEG_INFINITY));
    assert!(!queue.push_fling(0, 0, 0.0, 0.0));
    assert!(queue.is_empty());
}

#[test]
fn fling_samples_respect_max_count_and_delta_ceiling() {
    let mut queue = AndroidInputQueue::default();
    assert!(queue.push_fling(2, 3, 9_999.0, -9_999.0));
    let drained: Vec<_> = queue.drain().collect();
    assert!(!drained.is_empty());
    assert!(drained.len() <= MAX_FLING_SAMPLES);
    for sample in drained {
        assert!(matches!(
            sample,
            TouchInput::Pan { x: 2, y: 3, dx, dy }
            if dx.abs() <= MAX_FLING_DELTA && dy.abs() <= MAX_FLING_DELTA
        ));
    }
    assert!(queue.is_empty());
}

#[test]
fn multitouch_latches_fling_suppression_until_clean_single_contact() {
    let mut queue = AndroidInputQueue::default();
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 0,
        x: 0,
        y: 0,
        at_ms: 10,
    }));
    assert_eq!(queue.active_contacts(), 1);
    assert!(!queue.can_push_fling());

    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 1,
        x: 2,
        y: 2,
        at_ms: 12,
    }));
    assert_eq!(queue.active_contacts(), 2);
    assert!(queue.is_multitouch());

    assert!(queue.push_touch(TouchInput::Up {
        pointer_id: 1,
        x: 2,
        y: 2,
        at_ms: 20,
    }));
    assert!(queue.push_touch(TouchInput::Up {
        pointer_id: 0,
        x: 0,
        y: 0,
        at_ms: 24,
    }));
    assert_eq!(queue.active_contacts(), 0);
    assert!(queue.is_multitouch());
    assert!(!queue.can_push_fling());
    assert!(!queue.push_fling(0, 0, 800.0, 0.0));

    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 0,
        x: 1,
        y: 1,
        at_ms: 50,
    }));
    assert!(!queue.is_multitouch());
    assert!(queue.push_touch(TouchInput::Cancel { pointer_id: 0 }));
    assert!(queue.can_push_fling());
}

#[test]
fn overflow_cancels_open_contacts_on_drain_and_clears_latch() {
    let mut queue = AndroidInputQueue::default();
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 7,
        x: 0,
        y: 0,
        at_ms: 0,
    }));
    for step in 1..MAX_INPUT_SAMPLES {
        assert!(queue.push_touch(TouchInput::Move {
            pointer_id: 7,
            x: u16::try_from(step % 16).unwrap_or(0),
            y: 0,
        }));
    }
    assert_eq!(queue.remaining_capacity(), 0);
    assert!(!queue.push_touch(TouchInput::Move {
        pointer_id: 7,
        x: 1,
        y: 1,
    }));
    assert!(queue.is_overflowed());
    assert!(!queue.can_push_fling());

    let drained: Vec<_> = queue.drain().collect();
    assert_eq!(drained.len(), MAX_INPUT_SAMPLES + 1);
    assert!(matches!(
        drained.last(),
        Some(TouchInput::Cancel { pointer_id: 7 })
    ));
    assert!(!queue.is_overflowed());
    assert_eq!(queue.active_contacts(), 0);
    assert_eq!(queue.remaining_capacity(), MAX_INPUT_SAMPLES);
}
