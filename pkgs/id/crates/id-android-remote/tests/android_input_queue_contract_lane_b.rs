//! External-crate contract tests for `id_android_remote::android_input::AndroidInputQueue`.

use id_android_remote::android_input::{
    AndroidInputQueue, MAX_FLING_DELTA, MAX_FLING_SAMPLES, MAX_INPUT_SAMPLES,
};
use id_worlds::world_session::TouchInput;

#[test]
fn queue_debug_and_inspection_accessors_track_lifecycle() {
    let mut queue = AndroidInputQueue::default();
    assert!(queue.is_empty());
    assert_eq!(queue.len(), 0);
    assert!(!queue.is_overflowed());
    let dbg = format!("{queue:?}");
    assert!(dbg.contains("AndroidInputQueue"));

    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 7,
        x: 3,
        y: 4,
        at_ms: 10,
    }));
    assert!(!queue.is_empty());
    assert_eq!(queue.len(), 1);
    assert!(!queue.is_overflowed());

    let drained: Vec<_> = queue.drain().collect();
    assert_eq!(drained.len(), 1);
    assert!(queue.is_empty());
    assert_eq!(queue.len(), 0);
}

#[test]
fn overflow_latches_and_drains_sorted_cancellations_for_open_contacts() {
    let mut queue = AndroidInputQueue::default();
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 9,
        x: 1,
        y: 1,
        at_ms: 1,
    }));
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 2,
        x: 2,
        y: 2,
        at_ms: 2,
    }));
    for i in 2..MAX_INPUT_SAMPLES {
        assert!(queue.push_touch(TouchInput::Move {
            pointer_id: 9,
            x: (i % 16) as u16,
            y: 1,
        }));
    }
    assert_eq!(queue.len(), MAX_INPUT_SAMPLES);
    assert!(!queue.is_overflowed());

    // Next push trips overflow latch and is refused.
    assert!(!queue.push_touch(TouchInput::Move {
        pointer_id: 9,
        x: 0,
        y: 0,
    }));
    assert!(queue.is_overflowed());
    assert!(!queue.push_fling(1, 1, 500.0, 0.0));

    let drained: Vec<_> = queue.drain().collect();
    assert!(!queue.is_overflowed());
    assert!(queue.is_empty());
    assert_eq!(drained.len(), MAX_INPUT_SAMPLES + 2);
    assert!(matches!(
        drained[MAX_INPUT_SAMPLES],
        TouchInput::Cancel { pointer_id: 2 }
    ));
    assert!(matches!(
        drained[MAX_INPUT_SAMPLES + 1],
        TouchInput::Cancel { pointer_id: 9 }
    ));
}

#[test]
fn push_fling_rejects_invalid_inputs_and_preserves_queue_atomically() {
    let mut queue = AndroidInputQueue::default();

    // Out-of-range coordinates and non-finite velocities are rejected without mutation.
    assert!(!queue.push_fling(-1, 0, 500.0, 0.0));
    assert!(!queue.push_fling(0, -1, 500.0, 0.0));
    assert!(!queue.push_fling(0, 0, f64::NAN, 0.0));
    assert!(!queue.push_fling(0, 0, 0.0, f64::INFINITY));
    assert!(!queue.push_fling(0, 0, 0.0, 0.0));
    assert!(queue.is_empty());

    // Fill near capacity so a full fling batch does not fit; refusal must be atomic.
    let mut probe = AndroidInputQueue::default();
    assert!(probe.push_fling(2, 3, 2000.0, 0.0));
    let batch_len = probe.len();
    assert!(batch_len > 0 && batch_len <= MAX_FLING_SAMPLES);

    let keep = MAX_INPUT_SAMPLES - batch_len + 1;
    for i in 0..keep {
        assert!(queue.push_touch(TouchInput::Move {
            pointer_id: 0,
            x: (i % 8) as u16,
            y: 0,
        }));
    }
    assert_eq!(queue.len(), keep);
    assert!(!queue.push_fling(2, 3, 2000.0, 0.0));
    assert_eq!(queue.len(), keep);
    assert!(!queue.is_overflowed());

    // Verify bounded deltas on the valid probe batch.
    for sample in probe.drain() {
        assert!(matches!(
            sample,
            TouchInput::Pan { x: 2, y: 3, dx, dy }
                if dx.abs() <= MAX_FLING_DELTA && dy.abs() <= MAX_FLING_DELTA
        ));
    }
}
