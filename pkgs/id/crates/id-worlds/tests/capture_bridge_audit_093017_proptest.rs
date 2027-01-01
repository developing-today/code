//! Property-based audit tests for `id_worlds::capture_bridge`.
//!
//! Run `20261228-093017` — covers `advance_state` determinism and sensitivity,
//! `CaptureRing` create/append/recover round-trips, torn-tail truncation,
//! tamper/wrong-key fail-closed detection, and `should_seal` bounds.

use std::fs::OpenOptions;
use std::io::Write;

use id_worlds::capture_bridge::{
    CaptureConfig, CaptureError, CaptureRing, MAX_FRAME_BYTES, advance_state,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `advance_state` is deterministic and sensitive to changes in `state`,
    /// `seq`, and `frame` bytes.
    #[test]
    fn advance_state_is_deterministic_and_input_sensitive(
        state in any::<[u8; 32]>(),
        seq in 0u64..u64::MAX,
        frame in proptest::collection::vec(any::<u8>(), 1..128),
        flip_idx in any::<usize>(),
    ) {
        let out1 = advance_state(&state, seq, &frame);
        let out2 = advance_state(&state, seq, &frame);
        prop_assert_eq!(out1, out2);

        // Changing sequence changes output state.
        let out_seq = advance_state(&state, seq.wrapping_add(1), &frame);
        prop_assert_ne!(out1, out_seq);

        // Flipping one bit in the prior state changes output state.
        let mut alt_state = state;
        alt_state[0] ^= 0x01;
        prop_assert_ne!(out1, advance_state(&alt_state, seq, &frame));

        // Flipping one bit in the frame payload changes output state.
        let mut alt_frame = frame.clone();
        let idx = flip_idx % alt_frame.len();
        alt_frame[idx] ^= 0x80;
        prop_assert_ne!(out1, advance_state(&state, seq, &alt_frame));
    }

    /// Appending frames, flushing, and recovering with the same key reproduces
    /// the exact pending frames, `next_seq`, and chained `state` with zero
    /// torn bytes dropped.
    #[test]
    fn capture_ring_append_and_recover_roundtrip(
        mac_key in any::<[u8; 32]>(),
        anchor in any::<[u8; 32]>(),
        first_seq in 1u64..100_000u64,
        frames in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..96), 0..12),
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let path = dir.path().join("capture.ring");
        let cfg = CaptureConfig::DEFAULT;

        let Ok(mut ring) = CaptureRing::create(&path, mac_key, cfg, first_seq, anchor) else {
            return Err(TestCaseError::fail("CaptureRing::create failed"));
        };

        let mut expected_state = anchor;
        for (idx, frame) in frames.iter().enumerate() {
            let Ok(offset) = u64::try_from(idx) else {
                return Err(TestCaseError::fail("index overflow"));
            };
            let expected_seq = first_seq.saturating_add(offset);
            let Ok(seq) = ring.append(frame, 1_000u64.saturating_add(offset)) else {
                return Err(TestCaseError::fail("CaptureRing::append failed"));
            };
            prop_assert_eq!(seq, expected_seq);
            expected_state = advance_state(&expected_state, seq, frame);
        }
        if ring.flush().is_err() {
            return Err(TestCaseError::fail("CaptureRing::flush failed"));
        }
        prop_assert_eq!(ring.state(), expected_state);
        drop(ring);

        let Ok((recovered, stats)) = CaptureRing::recover(&path, mac_key, cfg, 2_000) else {
            return Err(TestCaseError::fail("CaptureRing::recover failed"));
        };
        let Ok(expected_count) = u32::try_from(frames.len()) else {
            return Err(TestCaseError::fail("frame count overflow"));
        };
        prop_assert_eq!(stats.frames_recovered, expected_count);
        prop_assert_eq!(stats.torn_bytes_dropped, 0);
        prop_assert_eq!(recovered.pending(), frames.as_slice());
        prop_assert_eq!(recovered.state(), expected_state);
        prop_assert_eq!(
            recovered.next_seq(),
            first_seq.saturating_add(u64::from(expected_count))
        );
    }

    /// Trailing garbage bytes appended after valid frames are dropped as a torn
    /// tail during `recover`, while all preceding valid frames are preserved.
    #[test]
    fn capture_ring_drops_torn_tail_bytes(
        mac_key in any::<[u8; 32]>(),
        anchor in any::<[u8; 32]>(),
        frames in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 1..64), 1..6),
        tail_junk in proptest::collection::vec(any::<u8>(), 1..20),
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let path = dir.path().join("torn.ring");
        let cfg = CaptureConfig::DEFAULT;

        let Ok(mut ring) = CaptureRing::create(&path, mac_key, cfg, 1, anchor) else {
            return Err(TestCaseError::fail("CaptureRing::create failed"));
        };
        for frame in &frames {
            if ring.append(frame, 100).is_err() {
                return Err(TestCaseError::fail("CaptureRing::append failed"));
            }
        }
        if ring.flush().is_err() {
            return Err(TestCaseError::fail("CaptureRing::flush failed"));
        }
        drop(ring);

        let Ok(mut file) = OpenOptions::new().append(true).open(&path) else {
            return Err(TestCaseError::fail("failed to open ring for tail append"));
        };
        // A torn tail is the prefix of a record whose write was cut short:
        // seq + declared length + a partial payload (the production torn-tail
        // test in capture_bridge_seal_and_replay.rs uses exactly this shape).
        // Bare random bytes whose bytes 8..12 declare an impossible length
        // (> MAX_FRAME_BYTES) are an altered record, not a torn one, and
        // recover fails closed on them (capture_bridge.rs record_len).
        let next_seq = 1u64.saturating_add(frames.len() as u64);
        let mut torn_tail = Vec::new();
        torn_tail.extend_from_slice(&next_seq.to_le_bytes());
        torn_tail.extend_from_slice(&100u32.to_le_bytes());
        torn_tail.extend_from_slice(&tail_junk);
        if file.write_all(&torn_tail).is_err() || file.flush().is_err() {
            return Err(TestCaseError::fail("failed to write torn tail"));
        }
        drop(file);

        let Ok((recovered, stats)) = CaptureRing::recover(&path, mac_key, cfg, 500) else {
            return Err(TestCaseError::fail("CaptureRing::recover failed on torn tail"));
        };
        let Ok(expected_count) = u32::try_from(frames.len()) else {
            return Err(TestCaseError::fail("frame count overflow"));
        };
        let Ok(expected_dropped) = u64::try_from(tail_junk.len().saturating_add(12)) else {
            return Err(TestCaseError::fail("tail len overflow"));
        };
        prop_assert_eq!(stats.frames_recovered, expected_count);
        prop_assert_eq!(stats.torn_bytes_dropped, expected_dropped);
        prop_assert_eq!(recovered.pending(), frames.as_slice());
    }

    /// Recovering a multi-record ring with a different MAC key fails closed
    /// with `CaptureError::Tampered` on the first sequence number.
    #[test]
    fn capture_ring_wrong_mac_key_fails_closed(
        mac_key in any::<[u8; 32]>(),
        anchor in any::<[u8; 32]>(),
        first_seq in 1u64..10_000u64,
        frame in proptest::collection::vec(any::<u8>(), 1..64),
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let path = dir.path().join("tamper.ring");
        let cfg = CaptureConfig::DEFAULT;

        let Ok(mut ring) = CaptureRing::create(&path, mac_key, cfg, first_seq, anchor) else {
            return Err(TestCaseError::fail("CaptureRing::create failed"));
        };
        // Two records: a lone unverifiable final record is dropped as torn
        // (capture_bridge.rs module doc / recover); a bad record followed by
        // more data fails closed as Tampered. Production's own wrong-key test
        // (capture_bridge_seal_and_replay.rs) likewise uses multiple frames.
        if ring.append(&frame, 100).is_err()
            || ring.append(&frame, 101).is_err()
            || ring.flush().is_err()
        {
            return Err(TestCaseError::fail("append/flush failed"));
        }
        drop(ring);

        let mut wrong_key = mac_key;
        wrong_key[0] ^= 0xFF;
        let res = CaptureRing::recover(&path, wrong_key, cfg, 200);
        match res {
            Err(CaptureError::Tampered { seq }) => prop_assert_eq!(seq, first_seq),
            Err(other) => {
                return Err(TestCaseError::fail(format!(
                    "expected Tampered, got {}",
                    other.class()
                )));
            }
            Ok(_) => {
                return Err(TestCaseError::fail(
                    "expected recovery with wrong MAC key to fail",
                ));
            }
        }
    }

    /// `should_seal` is always false when empty and respects both frame-count
    /// and elapsed-millisecond thresholds once frames are pending.
    #[test]
    fn capture_ring_should_seal_bounds(
        seal_every_frames in 1u32..8u32,
        seal_every_ms in 10u64..10_000u64,
        start_ms in 100u64..1_000_000u64,
        delta_before in 0u64..9u64,
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let path = dir.path().join("seal.ring");
        let cfg = CaptureConfig {
            seal_every_frames,
            seal_every_ms,
        };
        let Ok(mut ring) = CaptureRing::create(&path, [7u8; 32], cfg, 1, [0u8; 32]) else {
            return Err(TestCaseError::fail("CaptureRing::create failed"));
        };

        prop_assert!(!ring.should_seal(start_ms));
        if ring.append(b"frame-0", start_ms).is_err() {
            return Err(TestCaseError::fail("append failed"));
        }

        if seal_every_frames == 1 {
            prop_assert!(ring.should_seal(start_ms));
        } else {
            let before = start_ms.saturating_add(delta_before.min(seal_every_ms.saturating_sub(1)));
            prop_assert!(!ring.should_seal(before));
            prop_assert!(ring.should_seal(start_ms.saturating_add(seal_every_ms)));
        }
    }
}

#[test]
fn capture_ring_rejects_oversized_frame_and_seq_overflow_and_bad_header() -> Result<(), CaptureError>
{
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("limits.ring");
    let cfg = CaptureConfig::DEFAULT;

    let mut ring = CaptureRing::create(&path, [1u8; 32], cfg, u64::MAX, [2u8; 32])?;

    // Oversized frame is rejected before mutating pending/next_seq.
    let oversized = vec![0u8; MAX_FRAME_BYTES.saturating_add(1)];
    let err = ring.append(&oversized, 10);
    assert!(matches!(err, Err(CaptureError::FrameTooLarge { .. })));
    assert!(ring.pending().is_empty());

    // Appending at u64::MAX fails with SeqOverflow without corrupting state.
    let overflow = ring.append(b"ok", 10);
    assert!(matches!(overflow, Err(CaptureError::SeqOverflow)));
    assert!(ring.pending().is_empty());

    // Truncated header file returns BadHeader.
    let bad_path = dir.path().join("bad.ring");
    std::fs::write(&bad_path, b"IDCR")?;
    let bad = CaptureRing::recover(&bad_path, [1u8; 32], cfg, 10);
    assert!(matches!(bad, Err(CaptureError::BadHeader)));

    Ok(())
}
