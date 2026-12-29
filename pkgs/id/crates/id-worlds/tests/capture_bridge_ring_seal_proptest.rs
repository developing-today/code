//! Property-based tests for `id_worlds::capture_bridge` ring append/recovery,
//! state-hash chaining, torn-tail truncation, tamper detection, and seal bounds.

use std::fs::OpenOptions;
use std::io::Write as _;

use id_worlds::capture_bridge::{
    CaptureConfig, CaptureError, CaptureRing, MAX_FRAME_BYTES, advance_state,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn capture_ring_append_flush_and_recover_preserves_state_and_frames(
        mac_key in any::<[u8; 32]>(),
        anchor in any::<[u8; 32]>(),
        first_seq in 1_u64..10_000_u64,
        frames in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..96), 1..10),
        start_ms in 0_u64..100_000_u64,
    ) {
        let dir_res = tempfile::tempdir();
        prop_assert!(dir_res.is_ok());
        if let Ok(dir) = dir_res {
            let ring_path = dir.path().join("capture.ring");
            let config = CaptureConfig {
                seal_every_frames: 64,
                seal_every_ms: 5_000,
            };
            let ring_res = CaptureRing::create(&ring_path, mac_key, config, first_seq, anchor);
            prop_assert!(ring_res.is_ok());
            if let Ok(mut ring) = ring_res {
                let mut expected_state = anchor;
                let mut expected_seq = first_seq;
                for (idx, frame) in frames.iter().enumerate() {
                    let now_ms = start_ms.saturating_add(u64::try_from(idx).unwrap_or(0));
                    let seq_res = ring.append(frame, now_ms);
                    prop_assert!(seq_res.is_ok());
                    if let Ok(seq) = seq_res {
                        prop_assert_eq!(seq, expected_seq);
                    }
                    expected_state = advance_state(&expected_state, expected_seq, frame);
                    expected_seq = expected_seq.saturating_add(1);
                }
                prop_assert!(ring.flush().is_ok());
                prop_assert_eq!(ring.next_seq(), expected_seq);
                prop_assert_eq!(ring.state(), expected_state);
                prop_assert_eq!(ring.pending(), frames.as_slice());
                drop(ring);

                let recovered_res = CaptureRing::recover(&ring_path, mac_key, config, start_ms);
                prop_assert!(recovered_res.is_ok());
                if let Ok((recovered, info)) = recovered_res {
                    prop_assert_eq!(
                        info.frames_recovered,
                        u32::try_from(frames.len()).unwrap_or(u32::MAX)
                    );
                    prop_assert_eq!(info.torn_bytes_dropped, 0);
                    prop_assert_eq!(recovered.next_seq(), expected_seq);
                    prop_assert_eq!(recovered.state(), expected_state);
                    prop_assert_eq!(recovered.pending(), frames.as_slice());
                }
            }
        }
    }

    #[test]
    fn capture_ring_recover_drops_torn_tail_and_rejects_wrong_key_or_short_header(
        mac_key in any::<[u8; 32]>(),
        wrong_key in any::<[u8; 32]>(),
        anchor in any::<[u8; 32]>(),
        frames in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..48), 2..6),
        torn_tail in prop::collection::vec(any::<u8>(), 1..20),
    ) {
        prop_assume!(mac_key != wrong_key);
        let dir_res = tempfile::tempdir();
        prop_assert!(dir_res.is_ok());
        if let Ok(dir) = dir_res {
            let ring_path = dir.path().join("torn.ring");
            let config = CaptureConfig::DEFAULT;
            let ring_res = CaptureRing::create(&ring_path, mac_key, config, 1, anchor);
            prop_assert!(ring_res.is_ok());
            if let Ok(mut ring) = ring_res {
                for frame in &frames {
                    prop_assert!(ring.append(frame, 10).is_ok());
                }
                prop_assert!(ring.flush().is_ok());
                let expected_state = ring.state();
                drop(ring);

                // Wrong MAC key on a multi-record ring must fail closed with Tampered.
                let wrong_res = CaptureRing::recover(&ring_path, wrong_key, config, 10);
                prop_assert!(matches!(wrong_res, Err(CaptureError::Tampered { seq: 1 })), "expected Tampered seq 1");

                // Appending a torn partial tail is cleanly truncated. The tail is
                // written in the production torn-tail shape (seq + declared length +
                // partial payload, cf. capture_bridge_seal_and_replay.rs): bare random
                // bytes whose declared length exceeds MAX_FRAME_BYTES are an altered
                // record, not a torn one, and recover fails closed with Tampered.
                let mut torn = Vec::new();
                torn.extend_from_slice(
                    &u64::try_from(frames.len()).unwrap_or(0).saturating_add(1).to_le_bytes(),
                );
                torn.extend_from_slice(&100u32.to_le_bytes());
                torn.extend_from_slice(&[1, 2, 3]);
                let open_res = OpenOptions::new().append(true).open(&ring_path);
                prop_assert!(open_res.is_ok());
                if let Ok(mut file) = open_res {
                    prop_assert!(file.write_all(&torn).is_ok());
                    prop_assert!(file.flush().is_ok());
                }
                let _ = &torn_tail;

                let recovered_res = CaptureRing::recover(&ring_path, mac_key, config, 20);
                prop_assert!(recovered_res.is_ok());
                if let Ok((recovered, info)) = recovered_res {
                    prop_assert_eq!(
                        info.frames_recovered,
                        u32::try_from(frames.len()).unwrap_or(u32::MAX)
                    );
                    prop_assert_eq!(info.torn_bytes_dropped, 15);
                    prop_assert_eq!(recovered.state(), expected_state);
                    prop_assert_eq!(recovered.pending(), frames.as_slice());
                }

                // A truncated file shorter than the 48-byte ring header fails with BadHeader.
                let bad_path = dir.path().join("short.ring");
                prop_assert!(std::fs::write(&bad_path, b"IDCAP").is_ok());
                let bad_res = CaptureRing::recover(&bad_path, mac_key, config, 20);
                prop_assert!(matches!(bad_res, Err(CaptureError::BadHeader)));
            }
        }
    }

    #[test]
    fn capture_ring_should_seal_bounds_and_oversized_frame_refusal(
        mac_key in any::<[u8; 32]>(),
        anchor in any::<[u8; 32]>(),
        seal_every_frames in 2_u32..6_u32,
        seal_every_ms in 10_u64..1_000_u64,
        start_ms in 0_u64..10_000_u64,
    ) {
        let dir_res = tempfile::tempdir();
        prop_assert!(dir_res.is_ok());
        if let Ok(dir) = dir_res {
            let ring_path = dir.path().join("bounds.ring");
            let config = CaptureConfig {
                seal_every_frames,
                seal_every_ms,
            };
            let ring_res = CaptureRing::create(&ring_path, mac_key, config, 1, anchor);
            prop_assert!(ring_res.is_ok());
            if let Ok(mut ring) = ring_res {
                // Empty ring never triggers should_seal.
                prop_assert!(!ring.should_seal(start_ms));
                prop_assert!(!ring.should_seal(start_ms.saturating_add(seal_every_ms)));

                // Oversized frame fails closed without mutating ring state.
                let oversized = vec![0xAA_u8; MAX_FRAME_BYTES.saturating_add(1)];
                let over_res = ring.append(&oversized, start_ms);
                prop_assert!(matches!(
                    over_res,
                    Err(CaptureError::FrameTooLarge { len }) if len == MAX_FRAME_BYTES.saturating_add(1)
                ), "expected FrameTooLarge");
                prop_assert_eq!(ring.next_seq(), 1);
                prop_assert!(ring.pending().is_empty());
                prop_assert_eq!(ring.state(), anchor);

                // First valid frame starts the seal timer.
                prop_assert!(ring.append(b"frame-0", start_ms).is_ok());
                prop_assert!(!ring.should_seal(start_ms));
                prop_assert!(ring.should_seal(start_ms.saturating_add(seal_every_ms)));

                // Reaching seal_every_frames triggers should_seal immediately at start_ms.
                for idx in 1..seal_every_frames {
                    prop_assert!(ring.append(&idx.to_le_bytes(), start_ms).is_ok());
                }
                prop_assert!(ring.should_seal(start_ms));
            }
        }
    }
}
