//! Bounded Android touch/fling queue regression tests for `id-android-remote`.

use id_android_remote::android_input::{
    AndroidInputQueue, MAX_FLING_DELTA, MAX_FLING_SAMPLES, MAX_INPUT_SAMPLES,
};
use id_worlds::world_session::TouchInput;

#[test]
fn fling_batch_respects_delta_and_sample_caps_and_drains_cleanly() {
    let mut queue = AndroidInputQueue::default();
    assert!(queue.is_empty());
    assert_eq!(queue.remaining_capacity(), MAX_INPUT_SAMPLES);
    assert!(queue.can_push_fling());

    assert!(queue.push_fling(12, 8, 50_000.0, -50_000.0));
    assert!(!queue.is_empty());
    assert!(queue.len() <= MAX_FLING_SAMPLES);
    assert_eq!(queue.active_contacts(), 0);
    assert!(!queue.is_overflowed());

    let drained: Vec<TouchInput> = queue.drain().collect();
    assert!(!drained.is_empty());
    assert!(drained.len() <= MAX_FLING_SAMPLES);
    for sample in drained {
        match sample {
            TouchInput::Pan { x, y, dx, dy } => {
                assert_eq!(x, 12);
                assert_eq!(y, 8);
                assert!(dx.abs() <= MAX_FLING_DELTA);
                assert!(dy.abs() <= MAX_FLING_DELTA);
            }
            other => {
                assert!(
                    matches!(other, TouchInput::Pan { .. }),
                    "expected Pan sample from fling, got {other:?}"
                );
            }
        }
    }
    assert!(queue.is_empty());
    assert_eq!(queue.remaining_capacity(), MAX_INPUT_SAMPLES);
}

#[test]
fn fling_rejects_invalid_coordinates_non_finite_velocities_and_capacity_overflow() {
    let mut queue = AndroidInputQueue::default();

    // Negative or > u16::MAX coordinates and non-finite / zero velocities must be refused.
    assert!(!queue.push_fling(-1, 0, 200.0, 0.0));
    assert!(!queue.push_fling(0, 70_000, 200.0, 0.0));
    assert!(!queue.push_fling(4, 4, f64::NAN, 100.0));
    assert!(!queue.push_fling(4, 4, 100.0, f64::INFINITY));
    assert!(!queue.push_fling(4, 4, 0.0, 0.0));
    assert!(queue.is_empty());

    // Fill queue with repeated valid flings until atomic refusal at capacity boundary.
    let mut accepted = 0usize;
    while queue.push_fling(1, 1, 2000.0, 0.0) {
        accepted += 1;
        assert!(queue.len() <= MAX_INPUT_SAMPLES);
    }
    assert!(accepted >= 1);
    assert!(queue.len() <= MAX_INPUT_SAMPLES);
    assert!(!queue.is_overflowed());

    // Draining restores full capacity.
    let count = queue.drain().count();
    assert!(count >= accepted);
    assert!(queue.is_empty());
    assert!(queue.can_push_fling());
}
