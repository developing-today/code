//! In-memory serve-proxy DATA replay state — one resumption slice of
//! issue #14918 and decision #5792 §5.
//!
//! The buffer retains opaque DATA frames by stream until the peer reports
//! its highest contiguous delivered sequence. It is bounded by the design's
//! per-stream and per-connection credit windows, stores no durable state,
//! and never interprets payload bytes. Session tokens and signed RESUME
//! validation live in `serve_proxy_session`; transport integration remains
//! caller work.
//!
//! Testing oracle: after applying a delivered-up-to vector, the replay result
//! must equal the exact model suffix of DATA frames with greater sequence
//! numbers, preserving sequence order within each stream.

use std::collections::{HashMap, VecDeque};

use crate::serve_proxy::{
    Frame, FrameType, INITIAL_CONNECTION_CREDIT, INITIAL_STREAM_CREDIT, MAX_DATA_PAYLOAD,
};

/// Maximum ciphertext retained for one stream, matching its initial credit.
pub const MAX_STREAM_REPLAY_BYTES: u64 = INITIAL_STREAM_CREDIT;

/// Maximum ciphertext retained across the connection, matching its initial credit.
pub const MAX_CONNECTION_REPLAY_BYTES: u64 = INITIAL_CONNECTION_CREDIT;

/// Invalid replay-buffer operations. Errors never include frame payloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayError {
    /// Only DATA frames are retained.
    NotData,
    /// The stream is not open in this buffer.
    UnknownStream,
    /// Stream 0 is leg-level and carries no DATA.
    InvalidStreamId,
    /// The payload exceeds the DATA cap.
    PayloadTooLarge,
    /// The frame's sequence is not the next one for its stream.
    Sequence {
        /// The next sequence the stream accepts.
        expected: u64,
        /// The sequence the frame carried.
        actual: u64,
    },
    /// The stream's sequence space is used up.
    SequenceExhausted,
    /// The peer acknowledged less than it already had.
    AcknowledgementRegressed {
        /// The highest delivered sequence already recorded.
        delivered: u64,
        /// The lower sequence the peer now reported.
        acknowledged: u64,
    },
    /// The peer acknowledged a sequence that was never sent.
    AcknowledgementAhead {
        /// The highest sequence sent on the stream.
        sent: u64,
        /// The sequence the peer reported.
        acknowledged: u64,
    },
    /// Retaining the frame would exceed the per-stream ceiling.
    StreamCapacity,
    /// Retaining the frame would exceed the per-connection ceiling.
    ConnectionCapacity,
}

#[derive(Debug, Default)]
struct StreamReplay {
    last_sent: u64,
    delivered_up_to: u64,
    buffered_bytes: u64,
    frames: VecDeque<Frame>,
}

/// Bounded replay state for the DATA sent on one broker connection.
#[derive(Debug, Default)]
pub struct ReplayBuffer {
    streams: HashMap<u32, StreamReplay>,
    buffered_bytes: u64,
    buffered_frames: usize,
}

impl ReplayBuffer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts tracking a leg-local stream. Returns false for stream 0 or an
    /// already-open stream.
    pub fn open_stream(&mut self, stream_id: u32) -> bool {
        if stream_id == 0 || self.streams.contains_key(&stream_id) {
            return false;
        }
        self.streams.insert(stream_id, StreamReplay::default());
        true
    }

    /// Retains an opaque DATA frame before it is written to the transport.
    /// DATA sequence numbers start at one and must remain contiguous per
    /// stream. Buffer sizes cannot exceed the protocol credit ceilings.
    pub fn record_sent(&mut self, frame: Frame) -> Result<(), ReplayError> {
        if frame.ty != FrameType::Data {
            return Err(ReplayError::NotData);
        }
        if frame.stream_id == 0 {
            return Err(ReplayError::InvalidStreamId);
        }
        if frame.payload.len() > MAX_DATA_PAYLOAD {
            return Err(ReplayError::PayloadTooLarge);
        }
        let stream = self
            .streams
            .get_mut(&frame.stream_id)
            .ok_or(ReplayError::UnknownStream)?;
        let expected = stream
            .last_sent
            .checked_add(1)
            .ok_or(ReplayError::SequenceExhausted)?;
        if frame.seq != expected {
            return Err(ReplayError::Sequence {
                expected,
                actual: frame.seq,
            });
        }
        let bytes = frame.payload.len() as u64;
        if stream.buffered_bytes.saturating_add(bytes) > MAX_STREAM_REPLAY_BYTES {
            return Err(ReplayError::StreamCapacity);
        }
        if self.buffered_bytes.saturating_add(bytes) > MAX_CONNECTION_REPLAY_BYTES {
            return Err(ReplayError::ConnectionCapacity);
        }
        stream.last_sent = frame.seq;
        stream.buffered_bytes += bytes;
        self.buffered_bytes += bytes;
        self.buffered_frames = self.buffered_frames.saturating_add(1);
        stream.frames.push_back(frame);
        Ok(())
    }

    /// Checks, without changing any state, whether `resume_stream` would
    /// accept `delivered_up_to` for `stream_id`. Lets a caller validate a
    /// whole delivered-up-to vector before applying any of it.
    pub fn check_resume(&self, stream_id: u32, delivered_up_to: u64) -> Result<(), ReplayError> {
        let stream = self
            .streams
            .get(&stream_id)
            .ok_or(ReplayError::UnknownStream)?;
        if delivered_up_to < stream.delivered_up_to {
            return Err(ReplayError::AcknowledgementRegressed {
                delivered: stream.delivered_up_to,
                acknowledged: delivered_up_to,
            });
        }
        if delivered_up_to > stream.last_sent {
            return Err(ReplayError::AcknowledgementAhead {
                sent: stream.last_sent,
                acknowledged: delivered_up_to,
            });
        }
        Ok(())
    }

    /// The open stream ids, in ascending order.
    pub fn stream_ids(&self) -> Vec<u32> {
        let mut ids: Vec<u32> = self.streams.keys().copied().collect();
        ids.sort_unstable();
        ids
    }

    /// Applies the peer's highest contiguous delivered sequence and returns
    /// exactly the remaining unacknowledged tail for that stream.
    pub fn resume_stream(
        &mut self,
        stream_id: u32,
        delivered_up_to: u64,
    ) -> Result<Vec<Frame>, ReplayError> {
        self.check_resume(stream_id, delivered_up_to)?;
        let stream = self
            .streams
            .get_mut(&stream_id)
            .ok_or(ReplayError::UnknownStream)?;
        while let Some(frame) = stream
            .frames
            .pop_front_if(|frame| frame.seq <= delivered_up_to)
        {
            let bytes = frame.payload.len() as u64;
            stream.buffered_bytes = stream.buffered_bytes.saturating_sub(bytes);
            self.buffered_bytes = self.buffered_bytes.saturating_sub(bytes);
            self.buffered_frames = self.buffered_frames.saturating_sub(1);
        }
        stream.delivered_up_to = delivered_up_to;
        if stream.frames.is_empty() {
            return Ok(Vec::new());
        }
        Ok(stream.frames.iter().cloned().collect())
    }

    /// Stops retaining a closed stream and releases its in-memory bytes.
    pub fn close_stream(&mut self, stream_id: u32) -> bool {
        let Some(stream) = self.streams.remove(&stream_id) else {
            return false;
        };
        self.buffered_bytes = self.buffered_bytes.saturating_sub(stream.buffered_bytes);
        self.buffered_frames = self.buffered_frames.saturating_sub(stream.frames.len());
        true
    }

    /// Total ciphertext bytes currently retained across all open streams.
    #[must_use]
    pub fn buffered_bytes(&self) -> u64 {
        self.buffered_bytes
    }

    /// Total DATA frames currently retained across all open streams, in O(1).
    #[must_use]
    pub fn buffered_frame_count(&self) -> usize {
        self.buffered_frames
    }

    /// Number of currently tracked open streams, in O(1).
    #[must_use]
    pub fn open_stream_count(&self) -> usize {
        self.streams.len()
    }

    pub fn stream_buffered_bytes(&self, stream_id: u32) -> Option<u64> {
        self.streams
            .get(&stream_id)
            .map(|stream| stream.buffered_bytes)
    }

    pub fn last_sent(&self, stream_id: u32) -> Option<u64> {
        self.streams.get(&stream_id).map(|stream| stream.last_sent)
    }

    pub fn delivered_up_to(&self, stream_id: u32) -> Option<u64> {
        self.streams
            .get(&stream_id)
            .map(|stream| stream.delivered_up_to)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use proptest::prelude::*;

    use crate::serve_proxy::{Frame, FrameType, MAX_DATA_PAYLOAD};
    use crate::serve_proxy_resume::{
        MAX_CONNECTION_REPLAY_BYTES, MAX_STREAM_REPLAY_BYTES, ReplayBuffer, ReplayError,
    };

    fn data(stream_id: u32, seq: u64, payload: Vec<u8>) -> Frame {
        Frame::data(stream_id, seq, payload).expect("valid DATA frame")
    }

    #[test]
    fn resume_replays_only_the_unacknowledged_tail_per_stream() {
        let mut replay = ReplayBuffer::new();
        assert!(replay.open_stream(1));
        assert!(replay.open_stream(2));
        let first = data(1, 1, b"ciphertext-1".to_vec());
        let second = data(1, 2, b"ciphertext-2".to_vec());
        let other_stream = data(2, 1, b"other-stream".to_vec());
        replay.record_sent(first.clone()).unwrap();
        replay.record_sent(other_stream).unwrap();
        replay.record_sent(second.clone()).unwrap();

        assert_eq!(replay.resume_stream(1, 1).unwrap(), vec![second]);
        assert_eq!(
            replay.resume_stream(2, 0).unwrap(),
            vec![data(2, 1, b"other-stream".to_vec())]
        );
        assert_eq!(replay.buffered_bytes(), 24);
    }

    #[test]
    fn replay_is_bounded_by_protocol_credit_and_close_releases_it() {
        let mut replay = ReplayBuffer::new();
        assert!(replay.open_stream(1));
        for seq in 1..=4 {
            replay
                .record_sent(data(1, seq, vec![seq as u8; MAX_DATA_PAYLOAD]))
                .unwrap();
        }
        assert_eq!(replay.buffered_bytes(), MAX_STREAM_REPLAY_BYTES);
        assert_eq!(
            replay.record_sent(data(1, 5, vec![0])),
            Err(ReplayError::StreamCapacity)
        );
        assert!(replay.resume_stream(1, 4).unwrap().is_empty());
        assert_eq!(replay.buffered_bytes(), 0);
        replay
            .record_sent(data(1, 5, vec![5; MAX_DATA_PAYLOAD]))
            .unwrap();
        assert_eq!(replay.buffered_bytes(), MAX_DATA_PAYLOAD as u64);
        assert!(replay.close_stream(1));
        assert_eq!(replay.buffered_bytes(), 0);
    }

    #[test]
    fn connection_replay_is_bounded_by_the_aggregate_credit_window() {
        let mut replay = ReplayBuffer::new();
        for stream_id in 1..=16 {
            assert!(replay.open_stream(stream_id));
            for seq in 1..=4 {
                replay
                    .record_sent(data(
                        stream_id,
                        seq,
                        vec![stream_id as u8; MAX_DATA_PAYLOAD],
                    ))
                    .unwrap();
            }
        }
        assert_eq!(replay.buffered_bytes(), MAX_CONNECTION_REPLAY_BYTES);
        assert!(replay.open_stream(17));
        assert_eq!(
            replay.record_sent(data(17, 1, vec![17])),
            Err(ReplayError::ConnectionCapacity)
        );
    }

    #[test]
    fn stream_sequence_must_be_contiguous_and_only_data_is_buffered() {
        let mut replay = ReplayBuffer::new();
        assert!(replay.open_stream(5));
        assert_eq!(
            replay.record_sent(data(5, 2, vec![1])),
            Err(ReplayError::Sequence {
                expected: 1,
                actual: 2
            })
        );
        let control = Frame::new(FrameType::Ping, 0, 0, vec![]).unwrap();
        assert_eq!(replay.record_sent(control), Err(ReplayError::NotData));
        replay.record_sent(data(5, 1, vec![1])).unwrap();
        assert_eq!(
            replay.resume_stream(5, 2),
            Err(ReplayError::AcknowledgementAhead {
                sent: 1,
                acknowledged: 2
            })
        );
    }

    proptest! {
        #[test]
        fn replay_matches_the_exact_model_suffix(payloads in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..128), 0..64), ack_seed in any::<u8>()) {
            let mut replay = ReplayBuffer::new();
            prop_assert!(replay.open_stream(7));
            let frames = payloads.into_iter().enumerate().map(|(i, payload)| data(7, i as u64 + 1, payload)).collect::<Vec<_>>();
            for frame in &frames {
                replay.record_sent(frame.clone()).unwrap();
            }
            let acknowledged = if frames.is_empty() { 0 } else { u64::from(ack_seed) % (frames.len() as u64 + 1) };
            let expected = frames.iter().skip(acknowledged as usize).cloned().collect::<Vec<_>>();
            let expected_bytes = expected.iter().map(|frame| frame.payload.len()).sum::<usize>() as u64;
            prop_assert_eq!(replay.resume_stream(7, acknowledged).unwrap(), expected.clone());
            prop_assert_eq!(replay.buffered_bytes(), expected_bytes);
            prop_assert_eq!(replay.buffered_frame_count(), expected.len());
        }
    }

    #[test]
    fn o1_metrics_track_open_streams_and_buffered_frames_across_resume_and_close() {
        let mut replay = ReplayBuffer::new();
        assert_eq!(replay.open_stream_count(), 0);
        assert_eq!(replay.buffered_frame_count(), 0);

        assert!(replay.open_stream(1));
        assert!(replay.open_stream(2));
        assert_eq!(replay.open_stream_count(), 2);

        replay.record_sent(data(1, 1, b"aa".to_vec())).unwrap();
        replay.record_sent(data(1, 2, b"bbb".to_vec())).unwrap();
        replay.record_sent(data(2, 1, b"cccc".to_vec())).unwrap();
        assert_eq!(replay.buffered_frame_count(), 3);
        assert_eq!(replay.buffered_bytes(), 9);

        // Fully caught-up resume hits empty-tail fast path and decrements O(1) counts.
        assert!(replay.resume_stream(1, 2).unwrap().is_empty());
        assert_eq!(replay.buffered_frame_count(), 1);
        assert_eq!(replay.buffered_bytes(), 4);

        assert!(replay.close_stream(2));
        assert_eq!(replay.open_stream_count(), 1);
        assert_eq!(replay.buffered_frame_count(), 0);
        assert_eq!(replay.buffered_bytes(), 0);
    }
}
