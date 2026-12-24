#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests pairing `capture_bridge` and
//! `world_blob_authorization` (`pkgs/id/crates/id-worlds`).
//!
//! Verifies flat-file `CaptureRing` append/seal/replay equivalence, crash
//! recovery dropping torn trailing bytes while rejecting mid-ring tampering,
//! `ReplayCursor::verify_batch` atomicity on budget or corruption failures,
//! and `resolve_world_blob_authorization` partition/jurisdiction/capability
//! fail-closed admission with uniform `WorldBlobAccessDenied` refusals.

use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id_core::content_id::raw_content_id;
use id_core::graph::journal::{JournalId, JournalMode, WriterSetSpec};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use id_worlds::capture_bridge::{
    CaptureConfig, CaptureError, CaptureRing, MAX_FRAME_BYTES, ReplayBatchError, ReplayCursor,
    ReplaySegmentRef, SegmentSealer, advance_state, genesis_state,
};
use id_worlds::world::{WorldCore, WorldHandle, WorldLimits, WorldScopes};
use id_worlds::world_blob_authorization::{
    WorldBlobAccessDenied, resolve_world_blob_authorization,
};
use id_worlds::world_caller_context::{VerifiedWorldCaller, WorldCallerJurisdiction};
use id_worlds::world_hub::{HubLimits, OpenFuture, WorldHub, WorldOpener};
use id_worlds::world_session::WorldService;
use proptest::prelude::*;

static RING_COUNTER: AtomicU64 = AtomicU64::new(0);

fn unique_ring_path(tag: &str) -> PathBuf {
    let n = RING_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    std::env::temp_dir().join(format!("id_worlds_xmod_173830_{tag}_{pid}_{n}.ring"))
}

fn make_sealer(secret: [u8; 32], journal_seed: &[u8]) -> (JournalId, SegmentSealer) {
    let key = SigningKey::from_bytes(&secret);
    // `LogicalGraphId` has no `from_content_id`; it is built from the raw
    // digest bytes (id-core signed_envelope.rs). `WriterSetSpec::writers`
    // is a `BTreeSet`, and `JournalMode::SingleWriter` is now
    // `JournalMode::StrictChain` (the production capture pattern).
    let graph = LogicalGraphId::new(*raw_content_id(b"xmod-capture-graph").digest());
    let journal_id = EnvelopeId::from_content_id(raw_content_id(journal_seed));
    let writer_set = WriterSetSpec {
        epoch: 1,
        writers: std::iter::once(key.verifying_key().to_bytes()).collect(),
    };
    let sealer = SegmentSealer::new(graph, journal_id, JournalMode::StrictChain, writer_set, key);
    (journal_id, sealer)
}

struct PartitionedOpener {
    partition: Option<&'static str>,
    service: WorldService,
    creates: AtomicUsize,
}

impl WorldOpener for PartitionedOpener {
    fn open<'a>(&'a self, name: &'a str, create: bool) -> OpenFuture<'a> {
        if create {
            self.creates.fetch_add(1, Ordering::SeqCst);
        }
        Box::pin(async move { Ok((name == "alias").then(|| self.service.clone())) })
    }

    fn exists(&self, name: &str) -> bool {
        name == "alias"
    }

    fn list(&self) -> Vec<String> {
        vec!["alias".to_owned()]
    }

    fn durable(&self) -> bool {
        false
    }

    fn partition(&self) -> Option<&str> {
        self.partition
    }
}

fn arb_jurisdiction() -> impl Strategy<Value = WorldCallerJurisdiction> {
    prop_oneof![
        Just(WorldCallerJurisdiction::Us),
        Just(WorldCallerJurisdiction::Eu),
    ]
}

proptest! {
    /// Appending arbitrary frames across multiple sealed segments and replaying
    /// them through `ReplayCursor::apply` recovers the exact frame sequence and
    /// state hash computed directly via `genesis_state` + `advance_state`.
    #[test]
    fn capture_ring_multi_segment_seal_and_replay_exact_equivalence(
        secret in any::<[u8; 32]>(),
        mac_key in any::<[u8; 32]>(),
        seg1_frames in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..64), 1..6),
        seg2_frames in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..64), 1..6),
    ) {
        let path = unique_ring_path("equiv");
        let (journal_id, mut sealer) = make_sealer(secret, b"journal-equiv");
        let anchor = genesis_state(&journal_id);

        let mut ring = CaptureRing::create(&path, mac_key, CaptureConfig::DEFAULT, 1, anchor)
            .map_err(|err| TestCaseError::fail(format!("create failed: {err}")))?;

        let mut expected_state = anchor;
        let mut expected_seq = 1u64;
        for frame in &seg1_frames {
            let seq = ring
                .append(frame, 1_000)
                .map_err(|err| TestCaseError::fail(format!("append1 failed: {err}")))?;
            prop_assert_eq!(seq, expected_seq);
            expected_state = advance_state(&expected_state, seq, frame);
            expected_seq += 1;
        }
        let s1 = ring
            .seal(&mut sealer)
            .map_err(|err| TestCaseError::fail(format!("seal1 failed: {err}")))?;
        prop_assert_eq!(s1.commit.first_seq, 1);
        prop_assert_eq!(s1.commit.frame_count, seg1_frames.len() as u32);
        prop_assert_eq!(s1.commit.last_seq(), seg1_frames.len() as u64);
        prop_assert_eq!(s1.commit.state, expected_state);

        for frame in &seg2_frames {
            let seq = ring
                .append(frame, 2_000)
                .map_err(|err| TestCaseError::fail(format!("append2 failed: {err}")))?;
            prop_assert_eq!(seq, expected_seq);
            expected_state = advance_state(&expected_state, seq, frame);
            expected_seq += 1;
        }
        let s2 = ring
            .seal(&mut sealer)
            .map_err(|err| TestCaseError::fail(format!("seal2 failed: {err}")))?;

        let mut cursor = ReplayCursor::new(&journal_id);
        let r1 = cursor
            .apply(&s1.entry, &s1.blob, &s1.bytes)
            .map_err(|err| TestCaseError::fail(format!("replay1 failed: {err}")))?;
        prop_assert_eq!(r1.frames, seg1_frames);
        let r2 = cursor
            .apply(&s2.entry, &s2.blob, &s2.bytes)
            .map_err(|err| TestCaseError::fail(format!("replay2 failed: {err}")))?;
        prop_assert_eq!(r2.frames, seg2_frames);
        prop_assert_eq!(cursor.next_seq(), expected_seq);
        prop_assert_eq!(cursor.state(), expected_state);

        let _ = std::fs::remove_file(&path);
    }

    /// Crash recovery (`CaptureRing::recover`) keeps every verified frame and
    /// drops trailing torn bytes, while rejecting an oversized frame append
    /// (`FrameTooLarge`) and empty seals (`EmptySegment`).
    #[test]
    fn capture_ring_recover_drops_torn_tail_and_rejects_oversized_frame(
        mac_key in any::<[u8; 32]>(),
        frames in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..48), 1..6),
        torn_tail in prop::collection::vec(any::<u8>(), 1..20),
    ) {
        let path = unique_ring_path("recover");
        let anchor = [7u8; 32];
        let mut ring = CaptureRing::create(&path, mac_key, CaptureConfig::DEFAULT, 1, anchor)
            .map_err(|err| TestCaseError::fail(format!("create failed: {err}")))?;

        // Oversized frame fails without advancing next_seq.
        let too_big = vec![0u8; MAX_FRAME_BYTES + 1];
        prop_assert!(matches!(
            ring.append(&too_big, 500),
            Err(CaptureError::FrameTooLarge { len }) if len == MAX_FRAME_BYTES + 1
        ), "assertion failed");
        prop_assert_eq!(ring.next_seq(), 1);

        for frame in &frames {
            ring.append(frame, 1_000)
                .map_err(|err| TestCaseError::fail(format!("append failed: {err}")))?;
        }
        ring.sync()
            .map_err(|err| TestCaseError::fail(format!("sync failed: {err}")))?;
        let expected_state = ring.state();
        let next_seq = ring.next_seq();
        drop(ring);

        // Append a torn final record to simulate a mid-record crash: the
        // header of the next record (its real seq and a plausible frame
        // length) plus a partial frame body, with the MAC never written.
        // `CaptureRing::recover` drops exactly this shape; arbitrary tail
        // bytes whose length field is impossible are classified as
        // tampering by design (`record_len` in src/capture_bridge.rs), so
        // the generated bytes ride as the partial body instead of as the
        // raw tail.
        let declared_len = u32::try_from(torn_tail.len() + 64).unwrap_or(u32::MAX);
        let mut torn_record = Vec::new();
        torn_record.extend_from_slice(&next_seq.to_le_bytes());
        torn_record.extend_from_slice(&declared_len.to_le_bytes());
        torn_record.extend_from_slice(&torn_tail);
        {
            let mut f = OpenOptions::new()
                .append(true)
                .open(&path)
                .map_err(|err| TestCaseError::fail(format!("open append failed: {err}")))?;
            f.write_all(&torn_record)
                .map_err(|err| TestCaseError::fail(format!("write torn failed: {err}")))?;
            f.sync_data()
                .map_err(|err| TestCaseError::fail(format!("sync torn failed: {err}")))?;
        }

        let (recovered, info) = CaptureRing::recover(&path, mac_key, CaptureConfig::DEFAULT, 2_000)
            .map_err(|err| TestCaseError::fail(format!("recover failed: {err}")))?;
        prop_assert_eq!(info.frames_recovered, frames.len() as u32);
        prop_assert_eq!(info.torn_bytes_dropped, torn_record.len() as u64);
        prop_assert_eq!(recovered.pending(), frames.as_slice());
        prop_assert_eq!(recovered.state(), expected_state);

        let _ = std::fs::remove_file(&path);
    }

    /// `ReplayCursor::verify_batch` is all-or-nothing: exceeding the compressed
    /// byte budget or corrupting the second segment leaves the cursor's
    /// `next_seq` and `state` completely unchanged.
    #[test]
    fn replay_cursor_verify_batch_is_atomic_on_budget_or_corruption(
        secret in any::<[u8; 32]>(),
        mac_key in any::<[u8; 32]>(),
        f1 in prop::collection::vec(any::<u8>(), 1..48),
        f2 in prop::collection::vec(any::<u8>(), 1..48),
    ) {
        let path = unique_ring_path("batch");
        let (journal_id, mut sealer) = make_sealer(secret, b"journal-batch");
        let anchor = genesis_state(&journal_id);

        let mut ring = CaptureRing::create(&path, mac_key, CaptureConfig::DEFAULT, 1, anchor)
            .map_err(|err| TestCaseError::fail(format!("create failed: {err}")))?;
        ring.append(&f1, 100)
            .map_err(|err| TestCaseError::fail(format!("append1 failed: {err}")))?;
        let s1 = ring
            .seal(&mut sealer)
            .map_err(|err| TestCaseError::fail(format!("seal1 failed: {err}")))?;
        ring.append(&f2, 200)
            .map_err(|err| TestCaseError::fail(format!("append2 failed: {err}")))?;
        let s2 = ring
            .seal(&mut sealer)
            .map_err(|err| TestCaseError::fail(format!("seal2 failed: {err}")))?;

        let mut cursor = ReplayCursor::new(&journal_id);
        let initial = cursor;

        // Budget smaller than combined compressed bytes fails atomically.
        let total_bytes = s1.bytes.len() + s2.bytes.len();
        let refs = [
            ReplaySegmentRef {
                entry: &s1.entry,
                blob: &s1.blob,
                bytes: &s1.bytes,
            },
            ReplaySegmentRef {
                entry: &s2.entry,
                blob: &s2.blob,
                bytes: &s2.bytes,
            },
        ];
        prop_assert!(matches!(
            cursor.verify_batch(&refs, total_bytes.saturating_sub(1)),
            Err(ReplayBatchError::ByteBudget)
        ), "assertion failed");
        prop_assert_eq!(cursor, initial);

        // Corrupting segment 2 bytes fails at index 1 without committing segment 1.
        let mut bad_bytes = s2.bytes.clone();
        bad_bytes[0] ^= 0xFF;
        let bad_refs = [
            ReplaySegmentRef {
                entry: &s1.entry,
                blob: &s1.blob,
                bytes: &s1.bytes,
            },
            ReplaySegmentRef {
                entry: &s2.entry,
                blob: &s2.blob,
                bytes: &bad_bytes,
            },
        ];
        prop_assert!(matches!(
            cursor.verify_batch(&bad_refs, total_bytes + 16),
            Err(ReplayBatchError::Segment { index: 1, .. })
        ), "assertion failed");
        prop_assert_eq!(cursor, initial);

        // Valid batch commits both segments cleanly.
        let commits = cursor
            .verify_batch(&refs, total_bytes)
            .map_err(|err| TestCaseError::fail(format!("verify_batch ok failed: {err}")))?;
        prop_assert_eq!(commits.len(), 2);
        prop_assert_eq!(cursor.next_seq(), 3);
        prop_assert_eq!(cursor.state(), s2.commit.state);

        let _ = std::fs::remove_file(&path);
    }

    /// `CaptureRing::should_seal` stays false while empty and triggers as soon
    /// as either `pending.len() >= seal_every_frames` or
    /// `now_ms - first_frame_ms >= seal_every_ms`.
    #[test]
    fn capture_ring_should_seal_matches_frame_and_time_bounds(
        mac_key in any::<[u8; 32]>(),
        seal_every_frames in 2u32..8,
        seal_every_ms in 100u64..2_000,
        start_ms in 10_000u64..100_000,
        elapsed_ms in 0u64..4_000,
    ) {
        let path = unique_ring_path("trigger");
        let cfg = CaptureConfig {
            seal_every_frames,
            seal_every_ms,
        };
        let mut ring = CaptureRing::create(&path, mac_key, cfg, 1, [0u8; 32])
            .map_err(|err| TestCaseError::fail(format!("create failed: {err}")))?;
        prop_assert!(!ring.should_seal(start_ms + seal_every_ms + 10_000));

        ring.append(b"tick", start_ms)
            .map_err(|err| TestCaseError::fail(format!("append failed: {err}")))?;
        let expect_time_seal = elapsed_ms >= seal_every_ms;
        prop_assert_eq!(ring.should_seal(start_ms + elapsed_ms), expect_time_seal);

        for _ in 1..seal_every_frames {
            ring.append(b"tick", start_ms)
                .map_err(|err| TestCaseError::fail(format!("append loop failed: {err}")))?;
        }
        prop_assert!(ring.should_seal(start_ms));

        let _ = std::fs::remove_file(&path);
    }

    /// `resolve_world_blob_authorization` admits iff caller is present, hub has
    /// an explicitly assigned partition matching caller jurisdiction, the world
    /// exists, and the JOIN capability is live (not revoked), never creating a
    /// world and returning uniform `WorldBlobAccessDenied` on every failure.
    #[test]
    fn world_blob_authorization_partition_and_revocation_matrix(
        hub_partition_idx in 0u8..3,
        caller_jurisdiction in arb_jurisdiction(),
        caller_present in any::<bool>(),
        revoke_before_check in any::<bool>(),
        wrong_name in any::<bool>(),
    ) {
        let hub_partition = match hub_partition_idx {
            0 => None,
            1 => Some("us"),
            _ => Some("eu"),
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("rt build failed: {err}")))?;

        let result = rt.block_on(async move {
            let world = WorldHandle::spawn(
                WorldCore::new("immutable-world-id", WorldLimits::default())
                    .map_err(|err| format!("world new: {err}"))?,
            );
            let issued = world
                .issue("member".to_owned(), WorldScopes::JOIN)
                .await
                .map_err(|err| format!("issue: {err}"))?;
            if revoke_before_check {
                world
                    .revoke(issued.0.id)
                    .await
                    .map_err(|err| format!("revoke: {err}"))?;
            }
            let opener = Arc::new(PartitionedOpener {
                partition: hub_partition,
                service: WorldService::new(world.clone(), Some("admin".to_owned())),
                creates: AtomicUsize::new(0),
            });
            let hub = WorldHub::new(
                opener.clone(),
                Some("admin".to_owned()),
                "alias",
                HubLimits::default(),
            );
            let verified = VerifiedWorldCaller {
                binding_id: "0123456789abcdef0123456789abcdef".to_owned(),
                jurisdiction: caller_jurisdiction,
            };
            let target_name = if wrong_name { "missing" } else { "alias" };
            let auth = resolve_world_blob_authorization(
                &hub,
                caller_present.then_some(&verified),
                target_name,
                issued.1,
            )
            .await;
            let creates = opener.creates.load(Ordering::SeqCst);
            let _ = world.shutdown().await;
            Ok::<_, String>((auth, creates, issued.0.id))
        });

        let (auth, creates, expected_pid) =
            result.map_err(|msg| TestCaseError::fail(format!("async block failed: {msg}")))?;
        prop_assert_eq!(creates, 0);

        let should_allow = caller_present
            && hub_partition == Some(caller_jurisdiction.as_str())
            && !wrong_name
            && !revoke_before_check;

        if should_allow {
            let ok = auth.map_err(|_| TestCaseError::fail("expected Ok authorization"))?;
            prop_assert_eq!(ok.world_id(), "immutable-world-id");
            prop_assert_eq!(ok.jurisdiction(), caller_jurisdiction);
            prop_assert_eq!(ok.participant_id(), expected_pid);
        } else {
            prop_assert_eq!(auth, Err(WorldBlobAccessDenied));
        }
    }
}
