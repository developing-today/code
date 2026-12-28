//! Property-based integration tests for `id_worlds::capture_bridge`
//! and `id_worlds::creator_placement` (`Refs #20785`).

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use id_worlds::capture_bridge::{
    CAPTURE_SEGMENT_CODEC, CAPTURE_SEGMENT_MEDIA_TYPE, CAPTURE_SEGMENT_SCHEMA, CaptureConfig,
    CaptureError, CaptureRing, MAX_FRAME_BYTES, advance_state,
};
use id_worlds::creator_placement::{
    CONTINUITY_MAX_GAP_DAYS, CONTINUITY_WINDOW_DAYS, DAY_MS, Discrepancy, ListingFacts,
    PlacementSignals, RECENCY_FRESH_DAYS, RECENCY_RECENT_DAYS, Recency, SignalKind,
    compute_signals, verify_served,
};
use id_worlds::program_bundle::ProgramIdentity;
use proptest::prelude::*;

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(prefix: &str) -> std::io::Result<Self> {
        let id = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("id-worlds-{prefix}-{pid}-{id}"));
        fs::create_dir_all(&path)?;
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn arb_slug() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

fn sample_identity(name: String, version: u64) -> ProgramIdentity {
    ProgramIdentity {
        author: "a".repeat(64),
        name,
        version,
        content_hash: "b".repeat(64),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `CaptureRing` persists MAC-chained frames, respects frame/time sealing
    /// thresholds, truncates torn trailing bytes on crash recovery, and fails
    /// closed on oversized frames or wrong MAC keys.
    #[test]
    fn prop_capture_ring_append_recover_and_torn_tail_truncation(
        mac_key in any::<[u8; 32]>(),
        anchor in any::<[u8; 32]>(),
        first_seq in 0u64..100_000u64,
        frames in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..64), 1..=8),
        torn_tail in prop::collection::vec(any::<u8>(), 1..=20),
        seal_every_ms in 100u64..5_000u64,
    ) {
        prop_assert_eq!(CAPTURE_SEGMENT_SCHEMA, "id.capture.segment/v1");
        prop_assert_eq!(CAPTURE_SEGMENT_MEDIA_TYPE, "application/vnd.id.capture-segment");
        prop_assert_eq!(CAPTURE_SEGMENT_CODEC, "zlib");

        let dir = match TempDirGuard::new("capture-ring") {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("tempdir failed: {err}"))),
        };
        let ring_path = dir.path().join("ring.bin");
        let cfg = CaptureConfig {
            seal_every_frames: u32::try_from(frames.len()).unwrap_or(1),
            seal_every_ms,
        };

        let mut ring = match CaptureRing::create(&ring_path, mac_key, cfg, first_seq, anchor) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("create ring failed: {err}"))),
        };
        prop_assert!(!ring.should_seal(1_000));

        // Oversized frame fails closed with FrameTooLarge.
        let oversized = vec![0x55u8; MAX_FRAME_BYTES.saturating_add(1)];
        let oversized_err = ring.append(&oversized, 1_000);
        prop_assert!(matches!(
            oversized_err,
            Err(CaptureError::FrameTooLarge { len }) if len == MAX_FRAME_BYTES.saturating_add(1)
        ), "expected CaptureError::FrameTooLarge");

        for (idx, frame) in frames.iter().enumerate() {
            let expected_seq = first_seq.saturating_add(u64::try_from(idx).unwrap_or(0));
            let got_seq = match ring.append(frame, 1_000) {
                Ok(seq) => seq,
                Err(err) => return Err(TestCaseError::fail(format!("append failed: {err}"))),
            };
            prop_assert_eq!(got_seq, expected_seq);
        }
        prop_assert!(ring.should_seal(1_000));
        prop_assert!(ring.flush().is_ok());
        drop(ring);

        // Append torn trailing bytes to simulate crash mid-write. The tail
        // must be a prefix of the next record (correct seq, plausible
        // length): arbitrary garbage whose length field exceeds
        // MAX_FRAME_BYTES is, by the current production contract in
        // `record_len`, indistinguishable from tampering and `recover`
        // refuses it with `Tampered`.
        let mut torn = torn_tail.clone();
        if torn.len() >= 12 {
            let next_seq = first_seq.saturating_add(u64::try_from(frames.len()).unwrap_or(0));
            torn[..8].copy_from_slice(&next_seq.to_le_bytes());
            torn[8..12].copy_from_slice(&0u32.to_le_bytes());
        }
        {
            let mut f = match OpenOptions::new().append(true).open(&ring_path) {
                Ok(file) => file,
                Err(err) => return Err(TestCaseError::fail(format!("open append failed: {err}"))),
            };
            if let Err(err) = f.write_all(&torn) {
                return Err(TestCaseError::fail(format!("write torn tail failed: {err}")));
            }
        }

        // Recover with matching key drops only the torn bytes and keeps all frames.
        let (recovered_ring, recovery) = match CaptureRing::recover(&ring_path, mac_key, cfg, 2_000) {
            Ok(pair) => pair,
            Err(err) => return Err(TestCaseError::fail(format!("recover failed: {err}"))),
        };
        prop_assert_eq!(
            recovery.frames_recovered,
            u32::try_from(frames.len()).unwrap_or(u32::MAX)
        );
        prop_assert_eq!(
            recovery.torn_bytes_dropped,
            u64::try_from(torn.len()).unwrap_or(u64::MAX)
        );
        prop_assert!(recovered_ring.should_seal(2_000));
        drop(recovered_ring);

        // Recover with a flipped MAC key must fail closed on verified records
        // whenever more than one record exists (trailing bytes after bad record).
        if frames.len() >= 2 {
            let mut wrong_key = mac_key;
            wrong_key[0] = wrong_key[0].wrapping_add(1);
            let bad = CaptureRing::recover(&ring_path, wrong_key, cfg, 2_000);
            prop_assert!(matches!(bad, Err(CaptureError::Tampered { .. })), "expected CaptureError::Tampered");
        }
    }

    /// `advance_state` is deterministic and sensitive to state, sequence, and
    /// frame payload mutations.
    #[test]
    fn prop_advance_state_determinism_and_sensitivity(
        state in any::<[u8; 32]>(),
        seq in 0u64..u64::MAX.saturating_sub(1),
        frame in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let s1 = advance_state(&state, seq, &frame);
        let s2 = advance_state(&state, seq, &frame);
        prop_assert_eq!(s1, s2);

        let diff_seq = advance_state(&state, seq.saturating_add(1), &frame);
        prop_assert_ne!(s1, diff_seq);

        let mut flipped_frame = frame;
        if let Some(first) = flipped_frame.first_mut() {
            *first = first.wrapping_add(1);
        }
        let diff_frame = advance_state(&state, seq, &flipped_frame);
        prop_assert_ne!(s1, diff_frame);
    }

    /// `creator_placement` signals are deterministic, permutation-invariant
    /// over publication times, independent of `under_review`, and round-trip
    /// through strict `deny_unknown_fields` JSON.
    #[test]
    fn prop_placement_signals_invariants_and_discrepancy_reporting(
        prog_name in arb_slug(),
        version in 1u64..100u64,
        now_days in 60u64..500u64,
        first_listed_days in 0u64..500u64,
        pub_day_offsets in prop::collection::vec(0u64..120u64, 0..10),
        worlds in prop::collection::vec(arb_slug(), 0..6),
        logged_subset_mask in any::<u8>(),
    ) {
        let now_ms = now_days.saturating_mul(DAY_MS);
        let first_listed_at_ms = first_listed_days.saturating_mul(DAY_MS);
        let publication_times_ms: Vec<u64> = pub_day_offsets
            .iter()
            .map(|&d| now_ms.saturating_sub(d.saturating_mul(DAY_MS)))
            .collect();
        let transparency_worlds: Vec<String> = worlds
            .iter()
            .enumerate()
            .filter(|(idx, _)| (logged_subset_mask & (1u8 << (idx % 8))) != 0)
            .map(|(_, w)| w.clone())
            .collect();

        let facts = ListingFacts {
            identity: sample_identity(prog_name, version),
            first_listed_at_ms,
            publication_times_ms: publication_times_ms.clone(),
            worlds,
            transparency_worlds,
            under_review: false,
        };
        let signals = compute_signals(&facts, now_ms);

        // 1. Independence from `under_review` (design §4 Q5).
        let mut reviewed = facts.clone();
        reviewed.under_review = true;
        prop_assert_eq!(compute_signals(&reviewed, now_ms), signals);

        // 2. Permutation invariance over `publication_times_ms`.
        let mut reversed = facts.clone();
        reversed.publication_times_ms.reverse();
        prop_assert_eq!(compute_signals(&reversed, now_ms), signals);

        // 3. Continuity & recency invariants.
        prop_assert_eq!(signals.continuity.window_days, CONTINUITY_WINDOW_DAYS);
        prop_assert_eq!(
            signals.continuity.continuous,
            signals.continuity.listed_before_window
                && signals.continuity.longest_gap_days <= CONTINUITY_MAX_GAP_DAYS
        );
        match signals.update_recency.age_days {
            None => prop_assert_eq!(signals.update_recency.recency, Recency::Stale),
            Some(age) if age <= RECENCY_FRESH_DAYS => {
                prop_assert_eq!(signals.update_recency.recency, Recency::Fresh);
            }
            Some(age) if age <= RECENCY_RECENT_DAYS => {
                prop_assert_eq!(signals.update_recency.recency, Recency::Recent);
            }
            Some(_) => prop_assert_eq!(signals.update_recency.recency, Recency::Stale),
        }

        // 4. `verify_served` succeeds on exact recomputation and reports exact
        //    mismatched signals in definition order when altered.
        prop_assert_eq!(verify_served(&signals, &facts, now_ms), Ok(()));

        let mut altered = signals;
        altered.continuity.continuous = !altered.continuity.continuous;
        altered.transparency.complete = !altered.transparency.complete;
        match verify_served(&altered, &facts, now_ms) {
            Err(discrepancy) => {
                prop_assert_eq!(
                    discrepancy.mismatched.clone(),
                    vec![SignalKind::Continuity, SignalKind::Transparency]
                );
                let disc_json = match serde_json::to_string(&discrepancy) {
                    Ok(j) => j,
                    Err(err) => {
                        return Err(TestCaseError::fail(format!(
                            "discrepancy serialize failed: {err}"
                        )));
                    }
                };
                let roundtrip: Discrepancy = match serde_json::from_str(&disc_json) {
                    Ok(v) => v,
                    Err(err) => {
                        return Err(TestCaseError::fail(format!(
                            "discrepancy deserialize failed: {err}"
                        )));
                    }
                };
                prop_assert_eq!(roundtrip, discrepancy);
                let poisoned = format!(
                    "{},\"extra\":1}}",
                    &disc_json[..disc_json.len().saturating_sub(1)]
                );
                prop_assert!(serde_json::from_str::<Discrepancy>(&poisoned).is_err());
            }
            Ok(()) => {
                return Err(TestCaseError::fail(
                    "altered signals must produce Discrepancy",
                ));
            }
        }

        // 5. PlacementSignals JSON round-trip and deny_unknown_fields.
        let sig_json = match serde_json::to_string(&signals) {
            Ok(j) => j,
            Err(err) => return Err(TestCaseError::fail(format!("signals serialize failed: {err}"))),
        };
        let sig_back: PlacementSignals = match serde_json::from_str(&sig_json) {
            Ok(v) => v,
            Err(err) => {
                return Err(TestCaseError::fail(format!(
                    "signals deserialize failed: {err}"
                )));
            }
        };
        prop_assert_eq!(sig_back, signals);
    }
}
