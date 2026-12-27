//! Additive integration tests for `id_android_remote::android_input::AndroidInputQueue`
//! covering multi-pointer contact lifecycle, Up/Cancel contact clearing, and
//! fling delta bounds.

use id_android_remote::android_input::{
    AndroidInputQueue, MAX_FLING_DELTA, MAX_FLING_SAMPLES, MAX_INPUT_SAMPLES,
};
use id_worlds::world_session::TouchInput;

#[test]
fn up_and_cancel_clear_open_contacts_so_overflow_only_cancels_active_pointers() {
    let mut queue = AndroidInputQueue::default();

    // Pointer 1 goes Down then Up (closed); Pointer 3 goes Down then Cancel (closed);
    // Pointer 5 stays open.
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 1,
        x: 10,
        y: 10,
        at_ms: 1,
    }));
    assert!(queue.push_touch(TouchInput::Up {
        pointer_id: 1,
        x: 10,
        y: 10,
        at_ms: 2,
    }));
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 3,
        x: 12,
        y: 12,
        at_ms: 3,
    }));
    assert!(queue.push_touch(TouchInput::Cancel { pointer_id: 3 }));
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 5,
        x: 14,
        y: 14,
        at_ms: 4,
    }));

    while queue.len() < MAX_INPUT_SAMPLES {
        assert!(queue.push_touch(TouchInput::Move {
            pointer_id: 5,
            x: 15,
            y: 15,
        }));
    }
    assert!(!queue.is_overflowed());

    // Trigger overflow; only pointer 5 should receive a synthetic Cancel on drain.
    assert!(!queue.push_touch(TouchInput::Move {
        pointer_id: 5,
        x: 16,
        y: 16,
    }));
    assert!(queue.is_overflowed());

    let drained: Vec<_> = queue.drain().collect();
    assert_eq!(drained.len(), MAX_INPUT_SAMPLES + 1);
    assert!(matches!(
        drained[MAX_INPUT_SAMPLES],
        TouchInput::Cancel { pointer_id: 5 }
    ));
    assert!(!queue.is_overflowed());
    assert!(queue.is_empty());
}

#[test]
fn fling_sample_count_is_bounded_and_drain_resets_queue_for_reuse() {
    assert!(MAX_FLING_SAMPLES > 0);
    assert!(MAX_FLING_DELTA > 0);

    let mut queue = AndroidInputQueue::default();
    assert!(queue.push_fling(4, 6, 0.0, -4000.0));
    let count = queue.len();
    assert!(count > 0 && count <= MAX_FLING_SAMPLES);
    assert!(!queue.is_overflowed());

    let first_batch: Vec<_> = queue.drain().collect();
    assert_eq!(first_batch.len(), count);
    assert!(queue.is_empty());

    // Queue remains reusable after draining a fling batch.
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 0,
        x: 1,
        y: 2,
        at_ms: 50,
    }));
    assert_eq!(queue.len(), 1);
}
