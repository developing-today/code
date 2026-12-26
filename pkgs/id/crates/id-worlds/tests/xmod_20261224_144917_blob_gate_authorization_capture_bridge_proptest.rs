//! Cross-module property-based tests for `blob_gate`, `world_blob_authorization`,
//! and `capture_bridge` (`id-worlds` audit run `20261224-144917`, pick #3 `[48eb6fce4590]`).
//!
//! Covers atomic world-access snapshot refresh and hashseq decoding (`blob_gate`),
//! fail-closed uniform blob admission refusal (`world_blob_authorization`), and
//! capture-ring state chaining, crash recovery, and torn-tail truncation
//! (`capture_bridge`).

use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::sync::Arc;

use id_worlds::blob_gate::{FoldedWorlds, RefreshingWorlds, hashseq_children};
use id_worlds::capture_bridge::{CaptureConfig, CaptureRing, advance_state};
use id_worlds::world::JoinCapability;
use id_worlds::world_blob_authorization::{
    WorldBlobAccessDenied, resolve_world_blob_authorization,
};
use id_worlds::world_hub::{HubLimits, OpenFuture, WorldHub, WorldOpener};
use id_worlds::groups::worlds::Worlds;
use proptest::prelude::*;
use tempfile::TempDir;

#[derive(Debug)]
struct UnpartitionedOpener;

impl WorldOpener for UnpartitionedOpener {
    fn open<'a>(&'a self, _name: &'a str, _create: bool) -> OpenFuture<'a> {
        Box::pin(async { Ok(None) })
    }

    fn exists(&self, _name: &str) -> bool {
        false
    }

    fn list(&self) -> Vec<String> {
        Vec::new()
    }

    fn durable(&self) -> bool {
        false
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `RefreshingWorlds` always exposes a valid snapshot, preserves the prior
    /// snapshot when `try_refresh` receives `Err`, and `hashseq_children` never
    /// panics on arbitrary byte slices.
    #[test]
    fn prop_blob_gate_refreshing_worlds_and_hashseq_children(
        raw_bytes in prop::collection::vec(any::<u8>(), 0..192),
        should_fail in any::<bool>(),
    ) {
        let children = hashseq_children(&raw_bytes);
        prop_assert!(children.len() <= raw_bytes.len() / 32);

        let initial = FoldedWorlds::new(Worlds::empty(), HashMap::new());
        let refreshing = RefreshingWorlds::new(initial);
        let snap_before = refreshing
            .snapshot()
            .ok_or_else(|| TestCaseError::fail("initial snapshot missing"))?;

        if should_fail {
            let res: Result<(), &str> = refreshing.try_refresh(Err("transient rebuild error"));
            prop_assert_eq!(res, Err("transient rebuild error"));
            let snap_after = refreshing
                .snapshot()
                .ok_or_else(|| TestCaseError::fail("snapshot missing after failed refresh"))?;
            prop_assert!(Arc::ptr_eq(&snap_before, &snap_after));
        } else {
            let next = FoldedWorlds::new(Worlds::empty(), HashMap::new());
            let res: Result<(), &str> = refreshing.try_refresh(Ok(next));
            prop_assert_eq!(res, Ok(()));
            let snap_after = refreshing
                .snapshot()
                .ok_or_else(|| TestCaseError::fail("snapshot missing after ok refresh"))?;
            prop_assert!(!Arc::ptr_eq(&snap_before, &snap_after));
        }
    }

    /// `resolve_world_blob_authorization` fails closed with uniform
    /// `WorldBlobAccessDenied` when the caller is absent on any world name and
    /// capability token.
    #[test]
    fn prop_world_blob_authorization_denies_missing_caller(
        world_name in "[a-z0-9_-]{1,24}",
        cap_bytes in any::<[u8; 32]>(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;

        rt.block_on(async {
            let hub = WorldHub::new(
                Arc::new(UnpartitionedOpener),
                None,
                "alpha",
                HubLimits::default(),
            );
            let res = resolve_world_blob_authorization(
                &hub,
                None,
                &world_name,
                JoinCapability::from_wire(
                    cap_bytes.iter().map(|b| format!("{b:02x}")).collect(),
                ),
            )
            .await;
            prop_assert_eq!(res, Err(WorldBlobAccessDenied));
            Ok(())
        })?;
    }

    /// `advance_state` is deterministic and sensitive to sequence number and
    /// frame bytes; `CaptureRing::create` + `append` + `sync` + `recover`
    /// reproduces the exact pending frames and state hash while dropping torn
    /// trailing bytes.
    #[test]
    fn prop_capture_bridge_state_chain_and_ring_crash_recovery(
        mac_key in any::<[u8; 32]>(),
        anchor in any::<[u8; 32]>(),
        first_seq in 1u64..1_000,
        frames in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..64), 1..6),
        torn_len in 0usize..16,
    ) {
        // State transition determinism and seq sensitivity.
        let s1 = advance_state(&anchor, first_seq, &frames[0]);
        let s1_again = advance_state(&anchor, first_seq, &frames[0]);
        let s1_other_seq = advance_state(&anchor, first_seq.saturating_add(1), &frames[0]);
        prop_assert_eq!(s1, s1_again);
        prop_assert_ne!(s1, s1_other_seq);

        let dir = TempDir::new()
            .map_err(|err| TestCaseError::fail(format!("TempDir::new failed: {err}")))?;
        let ring_path = dir.path().join("capture.ring");
        let cfg = CaptureConfig {
            seal_every_frames: 64,
            seal_every_ms: 60_000,
        };

        let mut ring = CaptureRing::create(&ring_path, mac_key, cfg, first_seq, anchor)
            .map_err(|err| TestCaseError::fail(format!("CaptureRing::create failed: {err}")))?;

        let mut expected_state = anchor;
        for (idx, frame) in frames.iter().enumerate() {
            let seq = ring
                .append(frame, 10_000 + idx as u64)
                .map_err(|err| TestCaseError::fail(format!("append failed: {err}")))?;
            prop_assert_eq!(seq, first_seq + idx as u64);
            expected_state = advance_state(&expected_state, seq, frame);
        }
        ring.sync()
            .map_err(|err| TestCaseError::fail(format!("sync failed: {err}")))?;
        prop_assert_eq!(ring.state(), expected_state);
        prop_assert_eq!(ring.next_seq(), first_seq + frames.len() as u64);
        drop(ring);

        // Append a torn final record to simulate a mid-write crash: a
        // truncated prefix of the would-be next record (its sequence and a
        // plausible frame length, then partial bytes). Arbitrary garbage
        // bytes are NOT a torn write on current main — `recover` fails
        // closed with `Tampered` when the tail cannot be a prefix of a
        // valid record (an impossible declared length), matching
        // `capture_bridge`'s own recovery tests, whose torn tail is a
        // plausible partial record.
        let next_seq = first_seq + frames.len() as u64;
        let mut torn_tail = Vec::new();
        torn_tail.extend_from_slice(&next_seq.to_le_bytes());
        torn_tail.extend_from_slice(&42u32.to_le_bytes());
        torn_tail.extend_from_slice(&[0xA5; 42 + 32]);
        torn_tail.truncate(torn_len);
        if !torn_tail.is_empty() {
            let mut file = OpenOptions::new()
                .append(true)
                .open(&ring_path)
                .map_err(|err| TestCaseError::fail(format!("open append failed: {err}")))?;
            file.write_all(&torn_tail)
                .map_err(|err| TestCaseError::fail(format!("write torn tail failed: {err}")))?;
        }

        let (recovered, info) = CaptureRing::recover(&ring_path, mac_key, cfg, 20_000)
            .map_err(|err| TestCaseError::fail(format!("recover failed: {err}")))?;
        prop_assert_eq!(info.frames_recovered, frames.len() as u32);
        prop_assert_eq!(info.torn_bytes_dropped, torn_tail.len() as u64);
        prop_assert_eq!(recovered.state(), expected_state);
        prop_assert_eq!(recovered.next_seq(), first_seq + frames.len() as u64);
        prop_assert_eq!(recovered.pending(), frames.as_slice());
    }
}
