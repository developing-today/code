//! Property-based tests for `id_worlds::capture_bridge`.
//!
//! Audited source: `pkgs/id/crates/id-worlds/src/capture_bridge.rs`.
//! Covers `advance_state` cryptographic sensitivity, `CaptureRing` append/sync/
//! recover round-trips with torn tails, middle-record tamper detection, seal
//! threshold invariants, and oversized frame refusal.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::fs::OpenOptions;
use std::io::Write;

use id_worlds::capture_bridge::{
    CAPTURE_SEGMENT_CODEC, CAPTURE_SEGMENT_MEDIA_TYPE, CAPTURE_SEGMENT_SCHEMA, CaptureConfig,
    CaptureError, CaptureRing, MAX_FRAME_BYTES, MAX_SEGMENT_BODY_BYTES, MAX_SEGMENT_FRAMES,
    advance_state,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn advance_state_is_deterministic_and_input_sensitive(
        state in any::<[u8; 32]>(),
        seq in 0u64..(u64::MAX - 1),
        frame in prop::collection::vec(any::<u8>(), 0..=128),
        extra_byte in any::<u8>(),
    ) {
        let h1 = advance_state(&state, seq, &frame);
        let h2 = advance_state(&state, seq, &frame);
        prop_assert_eq!(h1, h2);

        let mut flipped_state = state;
        flipped_state[0] ^= 0x01;
        prop_assert_ne!(h1, advance_state(&flipped_state, seq, &frame));
        prop_assert_ne!(h1, advance_state(&state, seq + 1, &frame));

        let mut extended = frame.clone();
        extended.push(extra_byte);
        prop_assert_ne!(h1, advance_state(&state, seq, &extended));
    }

    #[test]
    fn capture_ring_append_sync_and_recover_roundtrip_with_torn_tail(
        mac_key in any::<[u8; 32]>(),
        anchor in any::<[u8; 32]>(),
        first_seq in 1u64..10_000u64,
        frames in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=128), 1..=8),
        torn_tail in prop::collection::vec(any::<u8>(), 0..=15),
        base_ms in 0u64..1_000_000u64,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ring.cap");
        let cfg = CaptureConfig::DEFAULT;

        let expected_state = {
            let mut ring = CaptureRing::create(&path, mac_key, cfg, first_seq, anchor).unwrap();
            prop_assert_eq!(ring.path(), path.as_path());
            prop_assert_eq!(ring.next_seq(), first_seq);
            prop_assert_eq!(ring.state(), anchor);
            prop_assert!(!ring.should_seal(base_ms));

            let mut state = anchor;
            for (i, frame) in frames.iter().enumerate() {
                let seq = ring.append(frame, base_ms.saturating_add(i as u64)).unwrap();
                prop_assert_eq!(seq, first_seq + (i as u64));
                state = advance_state(&state, seq, frame);
                prop_assert_eq!(ring.state(), state);
            }
            ring.sync().unwrap();
            state
        };

        // Model a genuine torn write: the tail must be a prefix of the next
        // record (correct seq, plausible length). Arbitrary garbage whose
        // length field exceeds MAX_FRAME_BYTES is, by the current production
        // contract in `record_len`, indistinguishable from tampering and
        // `recover` refuses it with `Tampered`.
        let mut torn = torn_tail.clone();
        if torn.len() >= 12 {
            let next_seq = first_seq + (frames.len() as u64);
            torn[..8].copy_from_slice(&next_seq.to_le_bytes());
            torn[8..12].copy_from_slice(&0u32.to_le_bytes());
        }
        if !torn.is_empty() {
            let mut file = OpenOptions::new().append(true).open(&path).unwrap();
            file.write_all(&torn).unwrap();
            file.sync_data().unwrap();
        }

        let (recovered, info) =
            CaptureRing::recover(&path, mac_key, cfg, base_ms.saturating_add(50)).unwrap();
        prop_assert_eq!(info.frames_recovered as usize, frames.len());
        prop_assert_eq!(info.torn_bytes_dropped, torn.len() as u64);
        prop_assert_eq!(recovered.pending(), frames.as_slice());
        prop_assert_eq!(recovered.state(), expected_state);
        prop_assert_eq!(recovered.next_seq(), first_seq + (frames.len() as u64));
        let recovered_dbg = format!("{recovered:?}");
        prop_assert!(recovered_dbg.contains("CaptureRing"));
    }

    #[test]
    fn capture_ring_detects_tampered_middle_record(
        mac_key in any::<[u8; 32]>(),
        anchor in any::<[u8; 32]>(),
        first_seq in 1u64..1_000u64,
        frame_a in prop::collection::vec(any::<u8>(), 1..=64),
        frame_b in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tamper.cap");
        {
            let mut ring =
                CaptureRing::create(&path, mac_key, CaptureConfig::DEFAULT, first_seq, anchor)
                    .unwrap();
            ring.append(&frame_a, 10).unwrap();
            ring.append(&frame_b, 20).unwrap();
            ring.sync().unwrap();
        }

        // Flip a payload byte inside the first record (header is 48 bytes; record starts with 8B seq + 4B len).
        let mut raw = std::fs::read(&path).unwrap();
        raw[48 + 12] ^= 0xFF;
        std::fs::write(&path, &raw).unwrap();

        let err = CaptureRing::recover(&path, mac_key, CaptureConfig::DEFAULT, 30).unwrap_err();
        prop_assert_eq!(err.class(), "tampered");
        prop_assert!(matches!(err, CaptureError::Tampered { seq } if seq == first_seq), "expected CaptureError::Tampered");
    }

    #[test]
    fn capture_ring_should_seal_thresholds_and_oversized_frame_refusal(
        mac_key in any::<[u8; 32]>(),
        anchor in any::<[u8; 32]>(),
        seal_frames in 2u32..=5u32,
        seal_ms in 10u64..=1000u64,
        start_ms in 0u64..100_000u64,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("thresholds.cap");
        let cfg = CaptureConfig {
            seal_every_frames: seal_frames,
            seal_every_ms: seal_ms,
        };
        let mut ring = CaptureRing::create(&path, mac_key, cfg, 1, anchor).unwrap();
        prop_assert!(!ring.should_seal(start_ms));

        let oversized = vec![0u8; MAX_FRAME_BYTES + 1];
        let err = ring.append(&oversized, start_ms).unwrap_err();
        prop_assert_eq!(err.class(), "frame_too_large");
        prop_assert!(ring.pending().is_empty());
        prop_assert_eq!(ring.next_seq(), 1);

        ring.append(b"hello", start_ms).unwrap();
        prop_assert!(!ring.should_seal(start_ms));
        prop_assert!(!ring.should_seal(start_ms + seal_ms - 1));
        prop_assert!(ring.should_seal(start_ms + seal_ms));

        for _ in 1..seal_frames {
            ring.append(b"x", start_ms).unwrap();
        }
        prop_assert!(ring.should_seal(start_ms));
    }
}

#[test]
fn capture_bridge_constants_and_defaults_are_sane() {
    assert_eq!(CAPTURE_SEGMENT_SCHEMA, "id.capture.segment/v1");
    assert_eq!(
        CAPTURE_SEGMENT_MEDIA_TYPE,
        "application/vnd.id.capture-segment"
    );
    assert_eq!(CAPTURE_SEGMENT_CODEC, "zlib");
    assert!(MAX_FRAME_BYTES > 0);
    assert!(MAX_SEGMENT_FRAMES > 0);
    assert!(MAX_SEGMENT_BODY_BYTES > 0);
    assert_eq!(CaptureConfig::default(), CaptureConfig::DEFAULT);
}
