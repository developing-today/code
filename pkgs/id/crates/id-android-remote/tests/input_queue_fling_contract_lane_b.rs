//! Public-API integration tests for `id_android_remote::android_input` (#1831).
//!
//! Exercises `AndroidInputQueue` coordinate/velocity bounds, multitouch fling
//! gating and recovery, and deterministic sorted pointer cancellation on queue
//! overflow without panicking assertions.

use std::fmt::Debug;

use id_android_remote::android_input::{
    AndroidInputQueue, MAX_FLING_DELTA, MAX_FLING_SAMPLES, MAX_INPUT_SAMPLES,
};
use id_worlds::world_session::TouchInput;

fn ensure(cond: bool, msg: &str) -> Result<(), String> {
    if cond {
        Ok(())
    } else {
        Err(msg.to_owned())
    }
}

fn ensure_eq<T: PartialEq + Debug>(left: &T, right: &T, label: &str) -> Result<(), String> {
    if left == right {
        Ok(())
    } else {
        Err(format!("{label}: expected {right:?}, got {left:?}"))
    }
}

#[test]
fn fling_rejects_out_of_range_coords_non_finite_and_subthreshold_velocity() -> Result<(), String> {
    let mut queue = AndroidInputQueue::default();

    for (x, y, vx, vy) in [
        (-1, 0, 500.0, 0.0),
        (0, -1, 0.0, 500.0),
        (65_536, 0, 500.0, 0.0),
        (0, 65_536, 0.0, 500.0),
        (10, 10, f64::NAN, 0.0),
        (10, 10, 0.0, f64::INFINITY),
        (10, 10, f64::NEG_INFINITY, 0.0),
        // Sub-threshold velocity: round(1.0 * 0.016) == 0 -> empty batch -> rejected.
        (10, 10, 1.0, -1.0),
    ] {
        ensure(
            !queue.push_fling(x, y, vx, vy),
            "invalid or subthreshold fling must be refused",
        )?;
        ensure_eq(&queue.drain().count(), &0, "refused fling must not enqueue")?;
    }

    Ok(())
}

#[test]
fn multitouch_blocks_fling_until_clean_single_contact_cycle() -> Result<(), String> {
    let mut queue = AndroidInputQueue::default();

    ensure(
        queue.push_touch(TouchInput::Down {
            pointer_id: 0,
            x: 10,
            y: 20,
            at_ms: 0,
        }),
        "first down accepted",
    )?;
    ensure(
        queue.push_touch(TouchInput::Down {
            pointer_id: 1,
            x: 30,
            y: 40,
            at_ms: 5,
        }),
        "second down accepted",
    )?;
    ensure(
        queue.push_touch(TouchInput::Up {
            pointer_id: 1,
            x: 30,
            y: 40,
            at_ms: 15,
        }),
        "second up accepted",
    )?;
    ensure(
        queue.push_touch(TouchInput::Up {
            pointer_id: 0,
            x: 10,
            y: 20,
            at_ms: 25,
        }),
        "first up accepted",
    )?;
    let _drained: Vec<_> = queue.drain().collect();

    // Multitouch flag persists after release until a clean single-contact cycle.
    ensure(
        !queue.push_fling(10, 20, 800.0, -400.0),
        "fling must stay blocked immediately after multitouch",
    )?;

    // Clean single-contact cycle resets multitouch gating.
    ensure(
        queue.push_touch(TouchInput::Down {
            pointer_id: 2,
            x: 12,
            y: 22,
            at_ms: 100,
        }),
        "clean down accepted",
    )?;
    ensure(
        queue.push_touch(TouchInput::Up {
            pointer_id: 2,
            x: 12,
            y: 22,
            at_ms: 140,
        }),
        "clean up accepted",
    )?;
    let _clean: Vec<_> = queue.drain().collect();

    ensure(
        queue.push_fling(12, 22, 1200.0, -600.0),
        "fling must succeed after clean single-contact release",
    )?;
    let fling: Vec<_> = queue.drain().collect();
    ensure(
        !fling.is_empty() && fling.len() <= MAX_FLING_SAMPLES,
        "fling length must be non-empty and within MAX_FLING_SAMPLES",
    )?;
    for sample in fling {
        match sample {
            TouchInput::Pan { x, y, dx, dy } => {
                ensure_eq(&(x, y), &(12, 22), "pan anchor coordinates")?;
                ensure(
                    dx.abs() <= MAX_FLING_DELTA && dy.abs() <= MAX_FLING_DELTA,
                    "pan delta exceeds MAX_FLING_DELTA",
                )?;
            }
            other => return Err(format!("expected TouchInput::Pan, got {other:?}")),
        }
    }

    Ok(())
}

#[test]
fn overflow_cancels_multiple_open_contacts_in_sorted_pointer_order() -> Result<(), String> {
    let mut queue = AndroidInputQueue::default();

    ensure(
        queue.push_touch(TouchInput::Down {
            pointer_id: 7,
            x: 1,
            y: 1,
            at_ms: 0,
        }),
        "down 7 accepted",
    )?;
    ensure(
        queue.push_touch(TouchInput::Down {
            pointer_id: 2,
            x: 2,
            y: 2,
            at_ms: 1,
        }),
        "down 2 accepted",
    )?;
    for _ in 2..MAX_INPUT_SAMPLES {
        ensure(
            queue.push_touch(TouchInput::Move {
                pointer_id: 7,
                x: 3,
                y: 3,
            }),
            "move within capacity accepted",
        )?;
    }

    // Next touch overflows and latches until drain().
    ensure(
        !queue.push_touch(TouchInput::Move {
            pointer_id: 2,
            x: 4,
            y: 4,
        }),
        "overflowing move must be refused",
    )?;
    ensure(
        !queue.push_fling(1, 1, 500.0, 0.0),
        "fling during overflow latch must be refused",
    )?;

    let drained: Vec<_> = queue.drain().collect();
    ensure_eq(
        &drained.len(),
        &(MAX_INPUT_SAMPLES + 2),
        "drained samples include both open-contact cancels",
    )?;
    ensure_eq(
        &drained[MAX_INPUT_SAMPLES],
        &TouchInput::Cancel { pointer_id: 2 },
        "lower pointer_id cancelled first",
    )?;
    ensure_eq(
        &drained[MAX_INPUT_SAMPLES + 1],
        &TouchInput::Cancel { pointer_id: 7 },
        "higher pointer_id cancelled second",
    )?;

    // Drain cleared the overflow latch so a fresh contact succeeds.
    ensure(
        queue.push_touch(TouchInput::Down {
            pointer_id: 9,
            x: 5,
            y: 5,
            at_ms: 200,
        }),
        "queue accepts fresh contact after overflow drain",
    )?;

    Ok(())
}
