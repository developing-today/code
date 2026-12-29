//! Bounded UI-to-session queue shared by JNI and transport tests.

use std::collections::{HashSet, VecDeque};

use id_worlds::world_session::TouchInput;

/// Maximum queued samples, including complete fling batches.
pub const MAX_INPUT_SAMPLES: usize = 256;
/// Maximum samples in one finite fling (16 ms steps, 3/4 decay).
pub const MAX_FLING_SAMPLES: usize = 32;
/// Maximum absolute surface-cell delta per axis per sample.
pub const MAX_FLING_DELTA: i64 = 32;

/// Ordered bridge queue. Contact samples are never converted into scroll.
#[derive(Debug, Default)]
pub struct AndroidInputQueue {
    samples: VecDeque<TouchInput>,
    contacts: HashSet<u32>,
    multitouch: bool,
    overflowed: bool,
}

impl AndroidInputQueue {
    /// Queue a contact sample, returning false on capacity exhaustion.
    /// Overflow cancels open contacts rather than leaving a stuck press.
    pub fn push_touch(&mut self, sample: TouchInput) -> bool {
        if self.overflowed {
            return false;
        }
        if self.samples.len() >= MAX_INPUT_SAMPLES || self.contacts.len() >= MAX_INPUT_SAMPLES {
            // Preserve queued releases and append cancellation on drain.
            // Refuse further samples until that drain, so cancellation
            // cannot itself be evicted by a producer flood.
            self.multitouch = true;
            self.overflowed = true;
            return false;
        }
        match &sample {
            TouchInput::Down { pointer_id, .. } => {
                if self.contacts.is_empty() {
                    self.multitouch = false;
                } else {
                    self.multitouch = true;
                }
                self.contacts.insert(*pointer_id);
            }
            TouchInput::Up { pointer_id, .. } | TouchInput::Cancel { pointer_id } => {
                self.contacts.remove(pointer_id);
            }
            TouchInput::Move { .. } => {}
            _ => return false,
        }
        self.samples.push_back(sample);
        true
    }

    /// Queue an entire finite fling, or refuse it atomically. Velocities
    /// are signed surface cells/second; coordinates are surface cells.
    pub fn push_fling(&mut self, x: i32, y: i32, vx: f64, vy: f64) -> bool {
        let (Ok(x), Ok(y)) = (u16::try_from(x), u16::try_from(y)) else {
            return false;
        };
        if self.overflowed
            || !self.contacts.is_empty()
            || self.multitouch
            || !vx.is_finite()
            || !vy.is_finite()
        {
            return false;
        }
        let (mut vx, mut vy) = (vx.clamp(-2000.0, 2000.0), vy.clamp(-2000.0, 2000.0));
        let mut batch = Vec::with_capacity(MAX_FLING_SAMPLES);
        for _ in 0..MAX_FLING_SAMPLES {
            let dx = (vx * 0.016).round() as i64;
            let dy = (vy * 0.016).round() as i64;
            if dx == 0 && dy == 0 {
                break;
            }
            batch.push(TouchInput::Pan { x, y, dx, dy });
            vx *= 0.75;
            vy *= 0.75;
        }
        if batch.is_empty() || self.samples.len().saturating_add(batch.len()) > MAX_INPUT_SAMPLES {
            return false;
        }
        self.samples.extend(batch);
        true
    }

    /// Number of currently queued samples awaiting drain.
    #[must_use]
    pub fn len(&self) -> usize {
        self.samples.len()
    }

    /// True when no samples are currently queued.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    /// True when capacity overflow has latched cancellation until the next drain.
    #[must_use]
    pub fn is_overflowed(&self) -> bool {
        self.overflowed
    }

    /// Number of currently active (pressed) touch contacts tracked by the queue.
    #[must_use]
    pub fn active_contacts(&self) -> usize {
        self.contacts.len()
    }

    /// Remaining sample slots before the queue reaches [`MAX_INPUT_SAMPLES`].
    #[must_use]
    pub fn remaining_capacity(&self) -> usize {
        MAX_INPUT_SAMPLES.saturating_sub(self.samples.len())
    }

    /// True when multi-touch or capacity overflow has latched fling suppression
    /// until the next clean single-contact press.
    #[must_use]
    pub fn is_multitouch(&self) -> bool {
        self.multitouch
    }

    /// True when the queue is in a state that can accept a new finite fling batch.
    #[must_use]
    pub fn can_push_fling(&self) -> bool {
        !self.overflowed
            && self.contacts.is_empty()
            && !self.multitouch
            && self.samples.len() < MAX_INPUT_SAMPLES
    }

    /// Drain samples in producer order for the gesture translator.
    pub fn drain(&mut self) -> impl Iterator<Item = TouchInput> + '_ {
        let mut cancelled = Vec::new();
        if self.overflowed {
            cancelled.extend(self.contacts.drain());
            cancelled.sort_unstable();
            self.overflowed = false;
        }
        self.samples.drain(..).chain(
            cancelled
                .into_iter()
                .map(|pointer_id| TouchInput::Cancel { pointer_id }),
        )
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use id_worlds::world_session::{AndroidGestureOutput, AndroidGestures};

    #[test]
    fn test_fling_bounds_order_and_termination() {
        // Oracle: independent fixed-step recurrence, clamped cells/sec,
        // rounded 16-ms deltas and 3/4 decay; finite length and FIFO order.
        for (vx, vy) in [(1000.0_f64, -500.0_f64), (1e30, -1e30), (0.0, 100.0)] {
            let mut queue = AndroidInputQueue::default();
            assert!(queue.push_fling(4, 2, vx, vy));
            let actual: Vec<_> = queue.drain().collect();
            let mut velocity = (vx.clamp(-2000.0, 2000.0), vy.clamp(-2000.0, 2000.0));
            let mut expected = Vec::new();
            for _ in 0..32 {
                let delta = (
                    (velocity.0 * 0.016).round() as i64,
                    (velocity.1 * 0.016).round() as i64,
                );
                if delta == (0, 0) {
                    break;
                }
                expected.push(delta);
                velocity = (velocity.0 * 0.75, velocity.1 * 0.75);
            }
            assert_eq!(actual.len(), expected.len());
            for (sample, (dx, dy)) in actual.into_iter().zip(expected) {
                assert!(dx.abs() <= MAX_FLING_DELTA && dy.abs() <= MAX_FLING_DELTA);
                assert!(
                    matches!(sample, TouchInput::Pan { x: 4, y: 2, dx: a, dy: b } if (a,b) == (dx,dy))
                );
            }
            assert_eq!(queue.drain().count(), 0);
        }
    }

    #[test]
    fn test_contact_drag_refuses_scroll_and_multitouch_stays_explicit() {
        // Oracle: AndroidGestures emits press/drag_move/release, refuses
        // the second contact; no fling is allowed until a clean release.
        let mut queue = AndroidInputQueue::default();
        assert!(queue.push_touch(TouchInput::Down {
            pointer_id: 0,
            x: 0,
            y: 0,
            at_ms: 0
        }));
        assert!(!queue.push_fling(0, 0, 1000.0, 0.0));
        assert!(queue.push_touch(TouchInput::Move {
            pointer_id: 0,
            x: 1,
            y: 0
        }));
        assert!(queue.push_touch(TouchInput::Up {
            pointer_id: 0,
            x: 1,
            y: 0,
            at_ms: 100
        }));
        assert!(queue.push_fling(1, 0, 1000.0, 0.0));
        let mut gestures = AndroidGestures::new();
        let outputs: Vec<_> = queue
            .drain()
            .flat_map(|sample| gestures.handle(sample))
            .collect();
        let frames: Vec<_> = outputs
            .into_iter()
            .map(|output| match output {
                AndroidGestureOutput::Frame(frame) => frame,
                AndroidGestureOutput::Refused { .. } => {
                    unreachable!("single contact must be supported")
                }
            })
            .collect();
        assert_eq!(frames[1]["event"], "drag_move");
        assert_eq!(frames[2]["event"], "release");
        assert!(frames[3..].iter().all(|frame| frame["event"] == "scroll"));
        queue.push_touch(TouchInput::Down {
            pointer_id: 0,
            x: 0,
            y: 0,
            at_ms: 200,
        });
        queue.push_touch(TouchInput::Down {
            pointer_id: 1,
            x: 0,
            y: 0,
            at_ms: 200,
        });
        queue.push_touch(TouchInput::Up {
            pointer_id: 1,
            x: 0,
            y: 0,
            at_ms: 210,
        });
        queue.push_touch(TouchInput::Up {
            pointer_id: 0,
            x: 0,
            y: 0,
            at_ms: 220,
        });
        assert!(!queue.push_fling(0, 0, 1000.0, 0.0));
        assert!(
            queue
                .drain()
                .flat_map(|sample| gestures.handle(sample))
                .any(|output| matches!(output, AndroidGestureOutput::Refused { .. }))
        );
    }

    #[test]
    fn test_gesture_translator_tap_pinch_and_cancelled_touch() {
        // Oracle (issue #26042): the design's gesture contract, driven
        // through this crate's queue exactly as the JNI worker drives it —
        // a tap is press + release classified as a click, a pinch is
        // refused by name (never merged, never queued as a contact), and
        // a cancelled touch ends the press with a cancel frame at the
        // last known cell, leaving no pressed state behind.
        let mut queue = AndroidInputQueue::default();
        assert!(queue.push_touch(TouchInput::Down {
            pointer_id: 0,
            x: 3,
            y: 4,
            at_ms: 1_000,
        }));
        assert!(queue.push_touch(TouchInput::Up {
            pointer_id: 0,
            x: 3,
            y: 4,
            at_ms: 1_100,
        }));
        // A pinch sample is not a contact sample: the queue refuses it
        // outright, so it can never reach the translator as a press.
        assert!(!queue.push_touch(TouchInput::PinchStart));
        assert!(queue.push_touch(TouchInput::Down {
            pointer_id: 0,
            x: 5,
            y: 5,
            at_ms: 2_000,
        }));
        assert!(queue.push_touch(TouchInput::Move {
            pointer_id: 0,
            x: 6,
            y: 5,
        }));
        assert!(queue.push_touch(TouchInput::Cancel { pointer_id: 0 }));

        let mut gestures = AndroidGestures::new();
        let outputs: Vec<_> = queue
            .drain()
            .flat_map(|sample| gestures.handle(sample))
            .collect();
        let frames: Vec<_> = outputs
            .iter()
            .map(|output| match output {
                AndroidGestureOutput::Frame(frame) => frame.clone(),
                AndroidGestureOutput::Refused { gesture, reason } => {
                    unreachable!("tap/cancel path must not refuse: {gesture} {reason}")
                }
            })
            .collect();
        assert_eq!(frames.len(), 5);
        assert_eq!(frames[0]["event"], "press");
        assert_eq!(frames[1]["event"], "release");
        assert_eq!(frames[1]["is_click"], true);
        assert_eq!(frames[1]["held_duration_ms"], 100);
        assert_eq!(frames[2]["event"], "press");
        assert_eq!(frames[3]["event"], "drag_move");
        assert_eq!(frames[4]["event"], "cancel");
        assert_eq!(
            (frames[4]["x"].as_u64(), frames[4]["y"].as_u64()),
            (Some(6), Some(5)),
            "cancel lands on the last moved-to cell"
        );
        assert!(
            gestures.disconnect().is_empty(),
            "a cancelled touch leaves no pressed contact"
        );

        // Pinch itself, fed to the translator as the design names it:
        // refused as gesture_not_in_subset, producing no frame.
        let mut gestures = AndroidGestures::new();
        assert_eq!(
            gestures.handle(TouchInput::PinchStart),
            vec![AndroidGestureOutput::Refused {
                gesture: "pinch",
                reason: "gesture_not_in_subset".to_owned(),
            }]
        );
        // And a second simultaneous contact (the start of a two-finger
        // pinch through the contact path) is refused multi_touch_deferred
        // without disturbing the primary press.
        assert!(matches!(
            gestures.handle(TouchInput::Down {
                pointer_id: 0,
                x: 1,
                y: 1,
                at_ms: 3_000,
            })[0],
            AndroidGestureOutput::Frame(_)
        ));
        assert_eq!(
            gestures.handle(TouchInput::Down {
                pointer_id: 1,
                x: 2,
                y: 2,
                at_ms: 3_010,
            }),
            vec![AndroidGestureOutput::Refused {
                gesture: "press",
                reason: "multi_touch_deferred".to_owned(),
            }]
        );
    }

    #[test]
    fn test_generated_fling_invariants_and_atomic_capacity() {
        // Oracle: independent invariants, not a duplicate conversion loop:
        // finite batches, fixed anchor, bounded monotone magnitude, preserved
        // sign, atomic rejection and a hard cap irrespective of velocity.
        // Deterministic bit-pattern generator covers signs/exponents without
        // adding a dependency to the small Android bridge crate.
        let mut bits = 0x1234_5678_9abc_def0_u64;
        for _ in 0..4096 {
            bits = bits.wrapping_mul(6364136223846793005).wrapping_add(1);
            let vx = f64::from_bits(bits);
            let vy = f64::from_bits(bits.rotate_left(23));
            let mut queue = AndroidInputQueue::default();
            let accepted = queue.push_fling(17, 29, vx, vy);
            let samples: Vec<_> = queue.drain().collect();
            assert_eq!(accepted, !samples.is_empty());
            assert!(samples.len() <= MAX_FLING_SAMPLES);
            let mut previous = (MAX_FLING_DELTA, MAX_FLING_DELTA);
            for sample in samples {
                let TouchInput::Pan { x, y, dx, dy } = sample else {
                    unreachable!()
                };
                assert_eq!((x, y), (17, 29));
                assert_ne!((dx, dy), (0, 0));
                assert!(dx.abs() <= previous.0 && dy.abs() <= previous.1);
                assert!(dx == 0 || (dx > 0) == (vx > 0.0));
                assert!(dy == 0 || (dy > 0) == (vy > 0.0));
                previous = (dx.abs(), dy.abs());
            }
            if vx.is_finite() && vy.is_finite() {
                for _ in 0..MAX_INPUT_SAMPLES + 1 {
                    let before = queue.samples.len();
                    if !queue.push_fling(17, 29, vx, vy) {
                        assert_eq!(queue.samples.len(), before, "no partial enqueue");
                        break;
                    }
                    assert!(queue.samples.len() <= MAX_INPUT_SAMPLES);
                }
            }
        }
    }

    #[test]
    fn test_generated_contact_state_is_independent_of_drain_schedule() {
        // Oracle: down is active until Up or Cancel, regardless of worker
        // drain boundaries; neither rejection nor a drain creates scroll.
        for schedule in 0_u32..256 {
            let mut queue = AndroidInputQueue::default();
            for step in 0..8 {
                assert!(queue.push_touch(TouchInput::Down {
                    pointer_id: step,
                    x: 0,
                    y: 0,
                    at_ms: u64::from(step) * 100,
                }));
                if schedule & (1 << step) != 0 {
                    queue.drain().for_each(drop);
                }
                let before = queue.samples.len();
                assert!(!queue.push_fling(0, 0, 1000.0, 0.0));
                assert_eq!(queue.samples.len(), before);
                let end = if step % 2 == 0 {
                    TouchInput::Up {
                        pointer_id: step,
                        x: 0,
                        y: 0,
                        at_ms: u64::from(step) * 100 + 50,
                    }
                } else {
                    TouchInput::Cancel { pointer_id: step }
                };
                assert!(queue.push_touch(end));
                if schedule & (1 << step) == 0 {
                    queue.drain().for_each(drop);
                }
                assert!(queue.contacts.is_empty());
                assert!(queue.push_fling(0, 0, 1000.0, 0.0));
                queue.drain().for_each(drop);
            }
        }
    }

    #[test]
    fn test_overflow_preserves_release_then_cancels_without_eviction() {
        // Oracle: a bounded queue retains FIFO contact frames and a terminal
        // cancel even when more UI events arrive before the worker drains.
        let mut queue = AndroidInputQueue::default();
        queue.push_touch(TouchInput::Down {
            pointer_id: 0,
            x: 0,
            y: 0,
            at_ms: 0,
        });
        for _ in 1..MAX_INPUT_SAMPLES {
            assert!(queue.push_touch(TouchInput::Move {
                pointer_id: 0,
                x: 1,
                y: 0
            }));
        }
        assert!(!queue.push_touch(TouchInput::Up {
            pointer_id: 0,
            x: 1,
            y: 0,
            at_ms: 100
        }));
        assert!(!queue.push_touch(TouchInput::Down {
            pointer_id: 1,
            x: 0,
            y: 0,
            at_ms: 200
        }));
        let samples: Vec<_> = queue.drain().collect();
        assert_eq!(samples.len(), MAX_INPUT_SAMPLES + 1);
        assert!(matches!(
            samples.last(),
            Some(TouchInput::Cancel { pointer_id: 0 })
        ));
        assert!(!queue.push_fling(0, 0, 1000.0, 0.0));
        let mut gestures = AndroidGestures::new();
        let outputs: Vec<_> = samples
            .into_iter()
            .flat_map(|sample| gestures.handle(sample))
            .collect();
        assert!(
            matches!(outputs.last(), Some(AndroidGestureOutput::Frame(frame)) if frame["event"] == "cancel")
        );
        assert!(
            gestures.disconnect().is_empty(),
            "overflow leaves no pressed contact"
        );
        assert!(queue.push_touch(TouchInput::Down {
            pointer_id: 2,
            x: 0,
            y: 0,
            at_ms: 300
        }));
        assert!(queue.push_touch(TouchInput::Up {
            pointer_id: 2,
            x: 0,
            y: 0,
            at_ms: 350
        }));
        assert!(
            queue.push_fling(0, 0, 1000.0, 0.0),
            "clean release recovers after overflow"
        );
    }

    #[test]
    fn test_invalid_and_saturated_fling_are_atomic() {
        // Oracle: invalid coordinates/nonfinite velocity cannot enter
        // the contract; capacity refusal never queues a partial batch.
        let mut queue = AndroidInputQueue::default();
        for (x, y, vx) in [
            (-1, 0, 1.0),
            (0, 65536, 1.0),
            (0, 0, f64::NAN),
            (0, 0, f64::INFINITY),
        ] {
            assert!(!queue.push_fling(x, y, vx, 0.0));
            assert_eq!(queue.drain().count(), 0);
        }
        let mut accepted = 0;
        while queue.push_fling(0, 0, 2000.0, 0.0) {
            accepted += 1;
            assert!(accepted <= MAX_INPUT_SAMPLES);
        }
        assert!(accepted > 0);
        let samples: Vec<_> = queue.drain().collect();
        assert!(samples.len() <= MAX_INPUT_SAMPLES);
        assert_eq!(samples.len() % accepted, 0);
    }

    #[test]
    fn test_queue_introspection_tracks_contacts_capacity_and_fling_readiness() {
        let mut queue = AndroidInputQueue::default();
        assert_eq!(queue.active_contacts(), 0);
        assert_eq!(queue.remaining_capacity(), MAX_INPUT_SAMPLES);
        assert!(!queue.is_multitouch());
        assert!(queue.can_push_fling());

        assert!(queue.push_touch(TouchInput::Down {
            pointer_id: 0,
            x: 1,
            y: 2,
            at_ms: 10,
        }));
        assert_eq!(queue.active_contacts(), 1);
        assert_eq!(queue.remaining_capacity(), MAX_INPUT_SAMPLES - 1);
        assert!(!queue.is_multitouch());
        assert!(!queue.can_push_fling());

        assert!(queue.push_touch(TouchInput::Down {
            pointer_id: 1,
            x: 2,
            y: 2,
            at_ms: 20,
        }));
        assert_eq!(queue.active_contacts(), 2);
        assert!(queue.is_multitouch());
        assert!(!queue.can_push_fling());

        assert!(queue.push_touch(TouchInput::Up {
            pointer_id: 1,
            x: 2,
            y: 2,
            at_ms: 30,
        }));
        assert!(queue.push_touch(TouchInput::Up {
            pointer_id: 0,
            x: 1,
            y: 2,
            at_ms: 40,
        }));
        assert_eq!(queue.active_contacts(), 0);
        assert!(
            queue.is_multitouch(),
            "multitouch latch stays set until next clean press"
        );
        assert!(!queue.can_push_fling());

        queue.drain().for_each(drop);
        assert_eq!(queue.remaining_capacity(), MAX_INPUT_SAMPLES);

        assert!(queue.push_touch(TouchInput::Down {
            pointer_id: 2,
            x: 0,
            y: 0,
            at_ms: 50,
        }));
        assert!(!queue.is_multitouch());
        assert!(queue.push_touch(TouchInput::Up {
            pointer_id: 2,
            x: 0,
            y: 0,
            at_ms: 60,
        }));
        assert!(queue.can_push_fling());
    }
}
