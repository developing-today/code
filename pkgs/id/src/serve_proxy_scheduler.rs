//! Priority and round-robin scheduling for serve-proxy DATA frames.
//!
//! Implements the scheduling part of #14918 / decision #5792 §3 without
//! coupling it to transport or mux-credit accounting. Control frames always
//! drain first; interactive DATA drains before bulk DATA; streams within each
//! DATA class take turns one frame at a time.

use std::collections::{HashMap, VecDeque};

use crate::serve_proxy::{ErrorReason, Frame, FrameType, HEADER_BYTES, SchedulingClass};

/// Maximum queued non-DATA frames per leg, independent of DATA credit.
pub const MAX_CONTROL_QUEUE_FRAMES: usize = 256;
/// Maximum aggregate control header + payload bytes per leg (1 MiB).
/// Count is also bounded so empty frames cannot accumulate metadata indefinitely.
pub const MAX_CONTROL_QUEUE_BYTES: usize = 1024 * 1024;

#[derive(Debug, Default)]
struct ClassQueue {
    ready: VecDeque<u32>,
    frames: HashMap<u32, VecDeque<Frame>>,
    queued_frames: usize,
}

impl ClassQueue {
    fn push(&mut self, stream_id: u32, frame: Frame) {
        let queue = self.frames.entry(stream_id).or_default();
        if queue.is_empty() {
            self.ready.push_back(stream_id);
        }
        queue.push_back(frame);
        self.queued_frames += 1;
    }

    fn pop(&mut self) -> Option<Frame> {
        while let Some(stream_id) = self.ready.pop_front() {
            let Some(queue) = self.frames.get_mut(&stream_id) else {
                continue;
            };
            let frame = queue.pop_front()?;
            self.queued_frames -= 1;
            if queue.is_empty() {
                self.frames.remove(&stream_id);
            } else {
                self.ready.push_back(stream_id);
            }
            return Some(frame);
        }
        None
    }

    fn remove_stream(&mut self, stream_id: u32) {
        if let Some(removed) = self.frames.remove(&stream_id) {
            self.queued_frames -= removed.len();
            self.ready.retain(|ready_id| *ready_id != stream_id);
        }
    }

    fn len(&self) -> usize {
        self.queued_frames
    }
}

/// A DATA stream's priority. Control is reserved for non-DATA frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamPriority {
    /// SSH-class and ID query traffic.
    Interactive,
    /// Bulk synchronization traffic.
    Bulk,
}

/// A leg-local scheduler. Control frames are FIFO and preempt DATA; DATA
/// streams are round-robin within their priority class. Controls are bounded by
/// [`MAX_CONTROL_QUEUE_FRAMES`] and [`MAX_CONTROL_QUEUE_BYTES`].
/// Design: [control queue bound](../../../doc/2026-12-06T03-15-00Z_design_control_queue_bound/2026-12-06T03-15-00Z_design_control_queue_bound.md).
#[derive(Debug, Default)]
pub struct Scheduler {
    control: VecDeque<Frame>,
    control_bytes: usize,
    priorities: HashMap<u32, StreamPriority>,
    interactive: ClassQueue,
    bulk: ClassQueue,
}

impl Scheduler {
    /// Register a nonzero stream ID. A duplicate registration is rejected.
    pub fn register_stream(&mut self, stream_id: u32, priority: StreamPriority) -> bool {
        if stream_id == 0 || self.priorities.contains_key(&stream_id) {
            return false;
        }
        self.priorities.insert(stream_id, priority);
        true
    }

    /// Remove a stream and any DATA queued for it. Returns whether it existed.
    pub fn close_stream(&mut self, stream_id: u32) -> bool {
        let Some(priority) = self.priorities.remove(&stream_id) else {
            return false;
        };
        match priority {
            StreamPriority::Interactive => self.interactive.remove_stream(stream_id),
            StreamPriority::Bulk => self.bulk.remove_stream(stream_id),
        }
        true
    }

    /// Enqueue one frame. DATA requires a registered stream; all other frame
    /// types enter the bounded FIFO control queue. Overflow returns a
    /// `BrokerRefused` ERROR directly (never queued), without modifying the queue.
    /// The caller can refuse/close the offending leg. DATA credit is unchanged.
    pub fn enqueue(&mut self, frame: Frame) -> Result<(), Frame> {
        if frame.ty != FrameType::Data {
            debug_assert_eq!(
                frame.ty.scheduling_class(),
                SchedulingClass::Control,
                "every non-DATA frame is a control frame"
            );
            // Subtract before comparing, avoiding overflow even for a directly
            // constructed Frame that has not passed through the wire codec.
            let available = MAX_CONTROL_QUEUE_BYTES - self.control_bytes;
            if self.control.len() >= MAX_CONTROL_QUEUE_FRAMES
                || frame.payload.len() > available.saturating_sub(HEADER_BYTES)
                || available < HEADER_BYTES
            {
                return Err(Frame::error(
                    ErrorReason::BrokerRefused,
                    "per-leg control queue capacity exceeded",
                ));
            }
            self.control_bytes += HEADER_BYTES + frame.payload.len();
            self.control.push_back(frame);
            return Ok(());
        }

        let Some(priority) = self.priorities.get(&frame.stream_id).copied() else {
            return Err(Frame::error(
                ErrorReason::ProtocolViolation,
                "DATA frame for an unregistered stream",
            ));
        };
        match priority {
            StreamPriority::Interactive => self.interactive.push(frame.stream_id, frame),
            StreamPriority::Bulk => self.bulk.push(frame.stream_id, frame),
        }
        Ok(())
    }

    /// Take the next frame: FIFO control first, then interactive DATA, then
    /// bulk DATA. Each DATA stream gets at most one frame per turn. Dequeuing
    /// releases control capacity immediately, before any transport write.
    pub fn pop_next(&mut self) -> Option<Frame> {
        if let Some(frame) = self.control.pop_front() {
            self.control_bytes -= HEADER_BYTES + frame.payload.len();
            return Some(frame);
        }
        self.interactive.pop().or_else(|| self.bulk.pop())
    }

    /// Number of frames currently waiting across all classes, in O(1) time.
    pub fn queued_frames(&self) -> usize {
        self.control.len() + self.interactive.len() + self.bulk.len()
    }

    /// Returns `true` when no control or DATA frames are queued.
    pub fn is_empty(&self) -> bool {
        self.queued_frames() == 0
    }

    /// Number of non-DATA control frames currently queued.
    pub fn control_queued_frames(&self) -> usize {
        self.control.len()
    }

    /// Aggregate header + payload bytes currently occupied by queued control frames.
    pub fn control_queued_bytes(&self) -> usize {
        self.control_bytes
    }

    /// Number of interactive-priority DATA frames currently queued.
    pub fn interactive_queued_frames(&self) -> usize {
        self.interactive.len()
    }

    /// Number of bulk-priority DATA frames currently queued.
    pub fn bulk_queued_frames(&self) -> usize {
        self.bulk.len()
    }

    /// Number of currently registered DATA streams across all priorities.
    pub fn active_stream_count(&self) -> usize {
        self.priorities.len()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn data(stream_id: u32, seq: u64) -> Frame {
        Frame::data(stream_id, seq, vec![seq as u8]).unwrap()
    }

    #[test]
    fn control_and_interactive_preempt_queued_bulk() {
        let mut scheduler = Scheduler::default();
        assert!(scheduler.register_stream(1, StreamPriority::Bulk));
        assert!(scheduler.register_stream(3, StreamPriority::Interactive));
        scheduler.enqueue(data(1, 1)).unwrap();
        scheduler.enqueue(data(3, 1)).unwrap();
        scheduler
            .enqueue(Frame::new(FrameType::Ping, 0, 0, Vec::new()).unwrap())
            .unwrap();

        assert_eq!(scheduler.pop_next().unwrap().ty, FrameType::Ping);
        assert_eq!(scheduler.pop_next().unwrap().stream_id, 3);
        assert_eq!(scheduler.pop_next().unwrap().stream_id, 1);
        assert_eq!(scheduler.pop_next(), None);
    }

    #[test]
    fn streams_take_one_frame_each_turn_within_a_class() {
        let mut scheduler = Scheduler::default();
        for id in [1, 3] {
            assert!(scheduler.register_stream(id, StreamPriority::Interactive));
        }
        scheduler.enqueue(data(1, 1)).unwrap();
        scheduler.enqueue(data(1, 2)).unwrap();
        scheduler.enqueue(data(3, 1)).unwrap();

        let output: Vec<_> = std::iter::from_fn(|| scheduler.pop_next())
            .map(|frame| (frame.stream_id, frame.seq))
            .collect();
        assert_eq!(output, [(1, 1), (3, 1), (1, 2)]);
    }

    #[test]
    fn invalid_data_and_duplicate_streams_are_rejected() {
        let mut scheduler = Scheduler::default();
        assert!(!scheduler.register_stream(0, StreamPriority::Bulk));
        assert!(scheduler.register_stream(1, StreamPriority::Bulk));
        assert!(!scheduler.register_stream(1, StreamPriority::Interactive));
        let error = scheduler.enqueue(data(7, 1)).unwrap_err();
        assert_eq!(
            error.error_reason().unwrap(),
            Some(ErrorReason::ProtocolViolation)
        );
        assert_eq!(scheduler.queued_frames(), 0);
    }

    #[test]
    fn closing_stream_discards_its_pending_frames_without_affecting_others() {
        let mut scheduler = Scheduler::default();
        assert!(scheduler.is_empty());
        assert!(scheduler.register_stream(1, StreamPriority::Bulk));
        assert!(scheduler.register_stream(3, StreamPriority::Bulk));
        assert_eq!(scheduler.active_stream_count(), 2);
        scheduler.enqueue(data(1, 1)).unwrap();
        scheduler.enqueue(data(3, 1)).unwrap();
        assert_eq!(scheduler.bulk_queued_frames(), 2);
        assert!(scheduler.close_stream(1));
        assert!(!scheduler.close_stream(1));
        assert_eq!(scheduler.active_stream_count(), 1);
        assert_eq!(scheduler.queued_frames(), 1);
        assert_eq!(scheduler.bulk_queued_frames(), 1);
        assert_eq!(scheduler.pop_next().unwrap().stream_id, 3);
        assert_eq!(scheduler.pop_next(), None);
        assert!(scheduler.is_empty());
        // Closing an already-drained stream leaves counters consistent and allows ID reuse.
        assert!(scheduler.close_stream(3));
        assert_eq!(scheduler.active_stream_count(), 0);
        assert!(scheduler.register_stream(3, StreamPriority::Interactive));
        scheduler.enqueue(data(3, 2)).unwrap();
        assert_eq!(scheduler.interactive_queued_frames(), 1);
        assert_eq!(scheduler.queued_frames(), 1);
    }

    #[test]
    fn per_class_counters_track_control_and_data_accurately() {
        let mut scheduler = Scheduler::default();
        assert!(scheduler.register_stream(1, StreamPriority::Interactive));
        assert!(scheduler.register_stream(2, StreamPriority::Bulk));
        let ping = Frame::new(FrameType::Ping, 0, 0, Vec::new()).unwrap();
        scheduler.enqueue(ping).unwrap();
        scheduler.enqueue(data(1, 1)).unwrap();
        scheduler.enqueue(data(2, 1)).unwrap();
        scheduler.enqueue(data(2, 2)).unwrap();

        assert_eq!(scheduler.control_queued_frames(), 1);
        assert_eq!(scheduler.control_queued_bytes(), HEADER_BYTES);
        assert_eq!(scheduler.interactive_queued_frames(), 1);
        assert_eq!(scheduler.bulk_queued_frames(), 2);
        assert_eq!(scheduler.queued_frames(), 4);

        assert_eq!(scheduler.pop_next().unwrap().ty, FrameType::Ping);
        assert_eq!(scheduler.control_queued_frames(), 0);
        assert_eq!(scheduler.control_queued_bytes(), 0);
        assert_eq!(scheduler.queued_frames(), 3);
    }

    proptest! {
        /// Oracle: every accepted frame is emitted exactly once and each stream's
        /// sequence remains FIFO, regardless of the interleaving of enqueue calls.
        #[test]
        fn scheduler_preserves_each_stream_fifo_and_emits_every_frame(
            events in prop::collection::vec((0u8..3, 0u8..8), 0..80)
        ) {
            let mut scheduler = Scheduler::default();
            let mut expected: HashMap<u32, Vec<u64>> = HashMap::new();
            for stream_id in 1..=3 {
                scheduler.register_stream(stream_id, StreamPriority::Interactive);
            }
            for (stream, seq) in events {
                let stream_id = u32::from(stream % 3) + 1;
                let seq = u64::from(seq);
                scheduler.enqueue(data(stream_id, seq)).unwrap();
                expected.entry(stream_id).or_default().push(seq);
            }

            let mut actual: HashMap<u32, Vec<u64>> = HashMap::new();
            while let Some(frame) = scheduler.pop_next() {
                actual.entry(frame.stream_id).or_default().push(frame.seq);
            }
            prop_assert_eq!(actual, expected);
            prop_assert_eq!(scheduler.queued_frames(), 0);
        }
    }
}
