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
#[derive(Default)]
pub struct AndroidInputQueue {
    samples: VecDeque<TouchInput>,
    contacts: HashSet<u32>,
    multitouch: bool,
}

impl AndroidInputQueue {
    /// Queue a contact sample, returning false on capacity exhaustion.
    /// Overflow cancels open contacts rather than leaving a stuck press.
    pub fn push_touch(&mut self, sample: TouchInput) -> bool {
        if self.samples.len() >= MAX_INPUT_SAMPLES {
            self.samples.clear();
            self.samples.extend(self.contacts.drain().map(|pointer_id| TouchInput::Cancel { pointer_id }));
            self.multitouch = true;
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
            _ => return false,
        }
        self.samples.push_back(sample);
        true
    }

    /// Queue an entire finite fling, or refuse it atomically. Velocities
    /// are signed surface cells/second; coordinates are surface cells.
    pub fn push_fling(&mut self, _x: i32, _y: i32, _vx: f64, _vy: f64) -> bool {
        false
    }

    /// Drain samples in producer order for the gesture translator.
    pub fn drain(&mut self) -> impl Iterator<Item = TouchInput> + '_ {
        self.samples.drain(..)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use id_worlds::world_session::AndroidGestures;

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
                let delta = ((velocity.0 * 0.016).round() as i64, (velocity.1 * 0.016).round() as i64);
                if delta == (0, 0) { break; }
                expected.push(delta);
                velocity = (velocity.0 * 0.75, velocity.1 * 0.75);
            }
            assert_eq!(actual.len(), expected.len());
            for (sample, (dx, dy)) in actual.into_iter().zip(expected) {
                assert!(dx.abs() <= MAX_FLING_DELTA && dy.abs() <= MAX_FLING_DELTA);
                assert!(matches!(sample, TouchInput::Pan { x: 4, y: 2, dx: a, dy: b } if (a,b) == (dx,dy)));
            }
            assert_eq!(queue.drain().count(), 0);
        }
    }

    #[test]
    fn test_contact_drag_refuses_scroll_and_multitouch_stays_explicit() {
        // Oracle: AndroidGestures emits press/drag_move/release, refuses
        // the second contact; no fling is allowed until a clean release.
        let mut queue = AndroidInputQueue::default();
        assert!(queue.push_touch(TouchInput::Down { pointer_id: 0, x: 0, y: 0, at_ms: 0 }));
        assert!(!queue.push_fling(0, 0, 1000.0, 0.0));
        assert!(queue.push_touch(TouchInput::Move { pointer_id: 0, x: 1, y: 0 }));
        assert!(queue.push_touch(TouchInput::Up { pointer_id: 0, x: 1, y: 0, at_ms: 100 }));
        assert!(queue.push_fling(1, 0, 1000.0, 0.0));
        let mut gestures = AndroidGestures::new();
        let outputs: Vec<_> = queue.drain().flat_map(|sample| gestures.handle(sample)).collect();
        let frames: Vec<_> = outputs.into_iter().map(|output| format!("{output:?}")).collect();
        assert!(frames[1].contains("drag_move"));
        assert!(frames[2].contains("release"));
        assert!(frames[3..].iter().all(|frame| frame.contains("scroll")));
        queue.push_touch(TouchInput::Down { pointer_id: 0, x: 0, y: 0, at_ms: 200 });
        queue.push_touch(TouchInput::Down { pointer_id: 1, x: 0, y: 0, at_ms: 200 });
        queue.push_touch(TouchInput::Up { pointer_id: 1, x: 0, y: 0, at_ms: 210 });
        queue.push_touch(TouchInput::Up { pointer_id: 0, x: 0, y: 0, at_ms: 220 });
        assert!(!queue.push_fling(0, 0, 1000.0, 0.0));
        assert!(queue.drain().flat_map(|sample| gestures.handle(sample)).any(|output| format!("{output:?}").contains("Refused")));
    }

    #[test]
    fn test_invalid_and_saturated_fling_are_atomic() {
        // Oracle: invalid coordinates/nonfinite velocity cannot enter
        // the contract; capacity refusal never queues a partial batch.
        let mut queue = AndroidInputQueue::default();
        for (x, y, vx) in [(-1, 0, 1.0), (0, 65536, 1.0), (0, 0, f64::NAN), (0, 0, f64::INFINITY)] {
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
}
