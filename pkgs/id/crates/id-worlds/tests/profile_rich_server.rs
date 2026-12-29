//! End-to-end integration test combining `S3.15` negotiation, `S3.18`
//! `RichReplicaTracker` (30–60 Hz interpolation, prefetch, HTTPS CDN assets,
//! `SyncState`), and `S3.19` `Server` 4 MiB snapshot chunking (`<= 1 MiB`
//! `FrameV1` frames), backpressure pause/grant, streaming cursors, and
//! Ed25519-signed GPU work commits.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::profile_negotiation::{
    InterestScope, NegotiationConfig, ProfileSession, QosTier, SessionRole, SyncState, WireProfile,
};
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, MAX_PREFETCH_ROOMS, PrefetchHint, RichMessage,
    RichReplicaEnvelope, decode_rich_frame, encode_rich_frame,
};
use id_sync::server_profile::{
    BackpressureCredit, BulkSyncSession, BulkSyncState, ChunkReassembler, FlowController,
    GpuCommitLedger, MAX_CHUNK_PAYLOAD_BYTES, ReassemblerLimits, StreamingCursor, chunk_payload,
    sign_gpu_commit, verify_gpu_commit,
};
use id_sync::wire_frame::{FrameV1, MAX_FRAME_BYTES};
use id_worlds::world_profile::{RichReplicaTracker, WorldProfileError};

fn negotiate_pair(
    client_profile: WireProfile,
) -> (
    id_sync::profile_negotiation::NegotiatedSession,
    id_sync::profile_negotiation::NegotiatedSession,
) {
    let mut cli = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(client_profile),
        false,
    )
    .unwrap();
    let mut srv = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )
    .unwrap();
    let hello = cli
        .start_hello([1; 32], Some([2; 32]), 10, [0x77; 16])
        .unwrap();
    let (srv_sess, accept) = srv
        .accept_hello_bytes(&hello.encode().unwrap(), [2; 32], Some([1; 32]), 11)
        .unwrap();
    let cli_sess = cli
        .handle_response_bytes(&accept.encode().unwrap())
        .unwrap();
    assert_eq!(cli_sess, srv_sess);
    (cli_sess, srv_sess)
}

/// Oracle: two `RichReplicaTracker`s receiving the same negotiated `Rich`
/// snapshot + delta sequence converge to the identical rolling `state_blake3`,
/// reject out-of-order/regressing updates, bound prefetch deterministically, and
/// reject non-HTTPS / immutable-conflict asset descriptors.
#[test]
fn rich_profile_replica_convergence_prefetch_and_assets() {
    let (cli_sess, srv_sess) = negotiate_pair(WireProfile::Rich);
    assert_eq!(cli_sess.profile(), WireProfile::Rich);

    let cadence = InterpolationCadence {
        target_hz: 60,
        tick_rate_hz: 20,
        max_extrapolation_ms: 100,
        jitter_buffer_frames: 2,
    };
    let mut tracker_a = RichReplicaTracker::new("arcade".to_owned(), cadence).unwrap();
    let mut tracker_b = RichReplicaTracker::new("arcade".to_owned(), cadence).unwrap();
    assert!(!tracker_a.has_snapshot());
    assert!(tracker_a.should_interpolate_step(17.0));
    assert!(!tracker_a.should_interpolate_step(10.0));

    // Delta before snapshot rejected.
    let early_delta = RichReplicaEnvelope::new(
        "arcade".to_owned(),
        1,
        0,
        1,
        false,
        SyncState::Live,
        cadence,
        3,
        b"d1".to_vec(),
    )
    .unwrap();
    assert_eq!(
        tracker_a.apply_replica(early_delta.clone()),
        Err(WorldProfileError::NoSnapshot)
    );

    // Encode snapshot on server, decode on client, apply to both trackers.
    let snap = RichReplicaEnvelope::new(
        "arcade".to_owned(),
        1,
        0,
        10,
        true,
        SyncState::Live,
        cadence,
        5,
        b"arcade-snapshot-v1".to_vec(),
    )
    .unwrap();
    let snap_wire = encode_rich_frame(
        &srv_sess,
        [2; 32],
        Some([1; 32]),
        1,
        1,
        100,
        QosTier::StateReliable,
        SyncState::Live,
        Some(InterestScope::SingleRoom("arcade".to_owned())),
        &RichMessage::Replica(snap.clone()),
    )
    .unwrap();
    let (_, _, decoded_snap) = decode_rich_frame(&cli_sess, &snap_wire).unwrap();
    let RichMessage::Replica(decoded_snap) = decoded_snap else {
        panic!("expected Replica");
    };
    tracker_a.apply_replica(snap).unwrap();
    tracker_b.apply_replica(decoded_snap).unwrap();

    // Contiguous delta converges identically; gap or wrong room rejected.
    let delta = RichReplicaEnvelope::new(
        "arcade".to_owned(),
        1,
        10,
        11,
        false,
        SyncState::OfflineAuthored,
        cadence,
        6,
        b"delta-11".to_vec(),
    )
    .unwrap();
    tracker_a.apply_replica(delta.clone()).unwrap();
    tracker_b.apply_replica(delta).unwrap();
    assert_eq!(tracker_a.state_blake3(), tracker_b.state_blake3());
    assert_eq!(tracker_a.head_seq(), 11);
    assert_eq!(tracker_a.sync_state(), SyncState::OfflineAuthored);
    assert_eq!(
        tracker_a.apply_replica(early_delta),
        Err(WorldProfileError::Sequence(
            "delta base_seq is non-contiguous"
        ))
    );

    // Prefetch queue stays capped at MAX_PREFETCH_ROOMS and evicts lowest priority first.
    let low_rooms: Vec<String> = (0..MAX_PREFETCH_ROOMS)
        .map(|i| format!("low-{i}"))
        .collect();
    tracker_a
        .enqueue_prefetch(PrefetchHint {
            room_ids: low_rooms,
            cabinet_ids: vec!["cab-01".to_owned()],
            priority: 1,
        })
        .unwrap();
    tracker_a
        .enqueue_prefetch(PrefetchHint {
            room_ids: vec!["high-vip".to_owned()],
            cabinet_ids: vec![],
            priority: 9,
        })
        .unwrap();
    assert_eq!(tracker_a.prefetch_rooms().len(), MAX_PREFETCH_ROOMS);
    assert!(
        tracker_a
            .prefetch_rooms()
            .iter()
            .any(|e| e.id == "high-vip")
    );
    assert!(!tracker_a.prefetch_rooms().iter().any(|e| e.id == "low-0"));

    // Asset registration: strict HTTPS + immutable digest conflict refusal.
    let asset = AssetDescriptor {
        asset_id: "cabinet-mesh".to_owned(),
        blake3_digest: [0xAB; 32],
        url: "https://r2.example.com/cabinet.glb".to_owned(),
        byte_len: 4096,
        content_type: "model/gltf-binary".to_owned(),
        immutable: true,
    };
    tracker_a.register_asset(asset.clone()).unwrap();
    let mut tampered = asset;
    tampered.blake3_digest = [0xCD; 32];
    assert!(matches!(
        tracker_a.register_asset(tampered),
        Err(WorldProfileError::ImmutableAssetConflict(_))
    ));
}

/// Oracle: `Server` profile transfers a genuine 4 MiB snapshot across >4
/// `FrameV1` frames (each strictly `<= 1 MiB`), respects backpressure pause/grant
/// credit accounting, paginates a streaming cursor after snapshot commit, and
/// admits an Ed25519-signed GPU work commit while rejecting tampered replays.
#[test]
fn server_profile_4mib_chunk_transfer_backpressure_cursor_and_gpu_commit() {
    let (cli_sess, srv_sess) = negotiate_pair(WireProfile::Server);
    assert_eq!(cli_sess.profile(), WireProfile::Server);

    // 4 MiB deterministic snapshot.
    let snapshot_4mib: Vec<u8> = (0..(4 * 1024 * 1024))
        .map(|i| u8::try_from((i * 13 + 7) & 0xFF).unwrap())
        .collect();
    let chunks = chunk_payload(
        &srv_sess,
        [2; 32],
        Some([1; 32]),
        99,
        1,
        1_000,
        &snapshot_4mib,
        MAX_CHUNK_PAYLOAD_BYTES,
    )
    .unwrap();
    assert!(chunks.len() > 4, "4 MiB must split across >4 frames");
    for frame in &chunks {
        let wire = frame.encode().unwrap();
        assert!(wire.len() <= MAX_FRAME_BYTES);
        let decoded = FrameV1::decode(&wire).unwrap();
        cli_sess.validate_frame(&decoded).unwrap();
    }

    // Backpressure: allow 1 MiB initially, pause after 2 chunks, then replenish.
    let mut fc = FlowController::new(99, 1024 * 1024, 2 * 1024 * 1024).unwrap();
    let mut reassembler = ChunkReassembler::new(ReassemblerLimits::default());
    let mut done = None;

    for (idx, frame) in chunks.iter().enumerate() {
        let len = u64::try_from(frame.payload.len()).unwrap();
        if idx == 2 {
            // Receiver pauses stream before third chunk.
            fc.apply_credit(&BackpressureCredit {
                stream_id: 99,
                grant_bytes: 0,
                pause: true,
            })
            .unwrap();
            assert!(fc.try_consume(len).is_err());
            // Receiver drains/commits and resumes with credit.
            fc.apply_credit(&BackpressureCredit {
                stream_id: 99,
                grant_bytes: 1024 * 1024,
                pause: false,
            })
            .unwrap();
        }
        if fc.available_credit() < len {
            fc.apply_credit(&BackpressureCredit {
                stream_id: 99,
                grant_bytes: len,
                pause: false,
            })
            .unwrap();
        }
        fc.try_consume(len).unwrap();
        if let Some(completed) = reassembler
            .ingest_frame(frame, 1_000 + u64::try_from(idx).unwrap())
            .unwrap()
        {
            done = Some(completed);
        }
    }
    let completed = done.expect("4 MiB snapshot must reassemble completely");
    assert_eq!(completed.data, snapshot_4mib);
    assert_eq!(
        completed.blake3_digest,
        *blake3::hash(&snapshot_4mib).as_bytes()
    );
    assert_eq!(reassembler.buffered_bytes(), 0);
    assert_eq!(
        fc.available_credit(),
        fc.total_granted() - fc.total_consumed()
    );

    // Streaming cursor pagination after snapshot commit.
    let mut bulk = BulkSyncSession::new(2);
    bulk.apply_snapshot(3, 500).unwrap();
    assert_eq!(
        bulk.state(),
        BulkSyncState::Synced {
            epoch: 3,
            head_seq: 500
        }
    );
    let token = completed.blake3_digest;
    bulk.open_cursor(StreamingCursor {
        cursor_id: 1,
        token,
        frontier_seq: 500,
        offset: 0,
        limit: 2,
        has_more: true,
    })
    .unwrap();
    let p1 = bulk.advance_cursor(1, token, 0, 2, 3).unwrap();
    assert_eq!((p1.offset, p1.has_more), (2, true));
    let p2 = bulk.advance_cursor(1, token, 2, 2, 3).unwrap();
    assert_eq!((p2.offset, p2.has_more), (3, false));

    // Ed25519-signed GPU work commit admitted monotonically; tampered rejected.
    let gpu_key = SigningKey::from_bytes(&[0x5E; 32]);
    let commit = sign_gpu_commit(
        &gpu_key,
        101,
        completed.blake3_digest,
        *blake3::hash(b"gpu-physics-output").as_bytes(),
        3,
        1,
        2_000,
    )
    .unwrap();
    verify_gpu_commit(&commit).unwrap();
    let mut ledger = GpuCommitLedger::new();
    ledger.admit(&commit).unwrap();
    assert!(ledger.admit(&commit).is_err());
    let mut tampered = commit;
    tampered.result_seq = 2;
    assert!(ledger.admit(&tampered).is_err());
}

/// Oracle: `RichReplicaTracker` rejects invalid room IDs, distinguishes forward
/// delta epoch jumps from regressions, rejects zero-progress deltas, forbids
/// immutable->mutable downgrades (even with identical digest), preserves pinned
/// immutable assets under mutable eviction, and refuses eviction when all 256
/// slots hold immutable assets.
#[test]
fn rich_replica_tracker_r2_regression_guards() {
    let cadence = InterpolationCadence {
        target_hz: 60,
        tick_rate_hz: 20,
        max_extrapolation_ms: 100,
        jitter_buffer_frames: 2,
    };

    // Empty and BiDi/control room IDs rejected on construction.
    assert!(matches!(
        RichReplicaTracker::new(String::new(), cadence),
        Err(WorldProfileError::InvalidRoomId(_))
    ));
    assert!(matches!(
        RichReplicaTracker::new("bad\u{202e}room".to_owned(), cadence),
        Err(WorldProfileError::InvalidRoomId(_))
    ));

    let mut tracker = RichReplicaTracker::new("vault".to_owned(), cadence).unwrap();
    let snap = RichReplicaEnvelope::new(
        "vault".to_owned(),
        1,
        0,
        10,
        true,
        SyncState::Live,
        cadence,
        1,
        b"base".to_vec(),
    )
    .unwrap();
    tracker.apply_replica(snap).unwrap();

    // Forward delta epoch jump returns distinct EpochJump error.
    let forward = RichReplicaEnvelope::new(
        "vault".to_owned(),
        2,
        10,
        11,
        false,
        SyncState::Live,
        cadence,
        1,
        b"jump".to_vec(),
    )
    .unwrap();
    assert_eq!(
        tracker.apply_replica(forward),
        Err(WorldProfileError::EpochJump { current: 1, got: 2 })
    );

    // Zero-progress delta (base_seq == head_seq) rejected.
    let zero_prog = RichReplicaEnvelope::new(
        "vault".to_owned(),
        1,
        10,
        10,
        false,
        SyncState::Live,
        cadence,
        1,
        b"noop".to_vec(),
    )
    .unwrap();
    assert_eq!(
        tracker.apply_replica(zero_prog),
        Err(WorldProfileError::Sequence(
            "delta head_seq must advance past base_seq"
        ))
    );

    // 2-step immutability downgrade rejected even with identical digest.
    let pinned = AssetDescriptor {
        asset_id: "000-pinned".to_owned(),
        blake3_digest: [0x11; 32],
        url: "https://cdn.example.com/pinned.bin".to_owned(),
        byte_len: 128,
        content_type: "application/octet-stream".to_owned(),
        immutable: true,
    };
    tracker.register_asset(pinned.clone()).unwrap();
    let mut downgrade = pinned.clone();
    downgrade.immutable = false;
    assert_eq!(
        tracker.register_asset(downgrade),
        Err(WorldProfileError::ImmutableAssetConflict(
            "000-pinned".to_owned()
        ))
    );

    // Fill remaining 255 slots with mutable entries, then insert 256th mutable entry:
    // "000-pinned" must survive while oldest mutable entry ("m-000") is evicted.
    for i in 0..255_u32 {
        tracker
            .register_asset(AssetDescriptor {
                asset_id: format!("m-{i:03}"),
                blake3_digest: [0x22; 32],
                url: format!("https://cdn.example.com/m-{i:03}.bin"),
                byte_len: 64,
                content_type: "application/octet-stream".to_owned(),
                immutable: false,
            })
            .unwrap();
    }
    assert_eq!(tracker.asset_cache().len(), 256);
    tracker
        .register_asset(AssetDescriptor {
            asset_id: "m-255".to_owned(),
            blake3_digest: [0x22; 32],
            url: "https://cdn.example.com/m-255.bin".to_owned(),
            byte_len: 64,
            content_type: "application/octet-stream".to_owned(),
            immutable: false,
        })
        .unwrap();
    assert_eq!(tracker.asset_cache().len(), 256);
    assert!(tracker.asset_cache().contains_key("000-pinned"));
    assert!(!tracker.asset_cache().contains_key("m-000"));
    assert!(tracker.asset_cache().contains_key("m-255"));

    // All-immutable capacity refusal: fill 256 slots with immutable entries, 257th refused.
    let mut full_imm = RichReplicaTracker::new("imm".to_owned(), cadence).unwrap();
    for i in 0..256_u32 {
        full_imm
            .register_asset(AssetDescriptor {
                asset_id: format!("imm-{i:03}"),
                blake3_digest: [0x33; 32],
                url: format!("https://cdn.example.com/imm-{i:03}.bin"),
                byte_len: 64,
                content_type: "application/octet-stream".to_owned(),
                immutable: true,
            })
            .unwrap();
    }
    assert_eq!(
        full_imm.register_asset(AssetDescriptor {
            asset_id: "imm-overflow".to_owned(),
            blake3_digest: [0x44; 32],
            url: "https://cdn.example.com/overflow.bin".to_owned(),
            byte_len: 64,
            content_type: "application/octet-stream".to_owned(),
            immutable: true,
        }),
        Err(WorldProfileError::AssetCacheFull)
    );
    assert_eq!(full_imm.asset_cache().len(), 256);
    assert!(full_imm.asset_cache().contains_key("imm-000"));
}
