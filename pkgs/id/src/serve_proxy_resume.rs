//! In-memory serve-proxy replay state — the first resumption slice of
//! issue #14918 and decision #5792 §5.
//!
//! Tests for this module use the protocol model as their oracle: after a
//! delivered-up-to vector is applied, replay contains exactly the DATA
//! frames with larger per-stream sequence numbers, in sequence order.

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use crate::serve_proxy::{Frame, FrameType};
    use crate::serve_proxy_resume::{ReplayBuffer, ReplayError};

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
        assert_eq!(replay.resume_stream(2, 0).unwrap(), vec![data(2, 1, b"other-stream".to_vec())]);
        assert_eq!(replay.buffered_bytes(), 24);
    }

    #[test]
    fn stream_sequence_must_be_contiguous_and_only_data_is_buffered() {
        let mut replay = ReplayBuffer::new();
        assert!(replay.open_stream(5));
        assert_eq!(replay.record_sent(data(5, 2, vec![1])), Err(ReplayError::Sequence { expected: 1, actual: 2 }));
        let control = Frame::new(FrameType::Ping, 0, 0, vec![]).unwrap();
        assert_eq!(replay.record_sent(control), Err(ReplayError::NotData));
        replay.record_sent(data(5, 1, vec![1])).unwrap();
        assert_eq!(replay.resume_stream(5, 2), Err(ReplayError::AcknowledgementAhead { sent: 1, acknowledged: 2 }));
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
            prop_assert_eq!(replay.resume_stream(7, acknowledged).unwrap(), expected);
            prop_assert_eq!(replay.buffered_bytes(), expected_bytes);
        }
    }
}
