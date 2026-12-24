//! Wave 2 pairwise cross-subsystem Super E2E integration tests exercising merged
//! `B4a` (tombstones, gallery HTTP, remote access) and `B4b` (wire profiles,
//! `thin_codec`, `rich_profile`, `server_profile`, discovery CLI wiring), plus
//! two-host `.idpack` federation and `GraphIndexLiveAdapter` revocation.
//!
//! Compiles and runs under both default features and `--all-features`
//! (`id-web`-specific tests are gated with `#[cfg(feature = "web")]`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod super_e2e_support;

use std::collections::BTreeSet;
use std::process::Command;

use ed25519_dalek::SigningKey;
use id_caps::world_caps::parse_wants;
use id_core::graph::live_query::{QueryFeed, decode_row_key};
use id_core::graph::live_sub::{DeltaOp, EndReason, HostConfig};
use id_core::graph::live_sub_wire::HostFrame;
use id_core::graph::query::{
    DisclosureProfile, GraphReadPolicy, Profile, Query, TermPattern, TriplePattern, Variable,
};
use id_core::graph::term::Term as GraphTerm;
use id_core::signed_envelope::LogicalGraphId;
use id_store::graph_index::{
    AssertionKey, GraphIndex, IndexBatch, IndexDurability, IndexedTriple, RetractionEntry,
};
use id_store::graph_live_feed::{GraphIndexLiveAdapter, LiveFeedError};
use id_sync::profile_negotiation::{
    CAP_FULL_REPLICA, CAP_GPU_COMMITS, CAP_KNOWN_MASK, CAP_PREFETCH_HINTS, CAP_STREAMING_CURSORS,
    FrameMetadata, InterestScope, NegotiationConfig, ProfileSession, QosTier, SessionRole,
    SyncState, WireProfile,
};
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, PrefetchHint, RichReplicaEnvelope,
};
use id_sync::server_profile::{
    BackpressureCredit, ChunkReassembler, FlowController, GpuCommitLedger, ReassemblerLimits,
    chunk_payload, sign_gpu_commit, verify_gpu_commit,
};
use id_sync::thin_codec::{ThinMessage, decode_thin_frame, encode_thin_frame};
use id_sync::wire_frame::FrameKind;
use id_worlds::world::{JournalEntry, WorldJournal};
use id_worlds::world_profile::RichReplicaTracker;
use id_worlds::world_store::FileJournal;
use serde_json::{Value, json};
use tempfile::TempDir;

use super_e2e_support::{OracleId, OracleTracker, id_binary, run_id_cli};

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
    let hello = cli.start_hello([1; 32], None, 1, [7; 16]).unwrap();
    let (srv_sess, accept) = srv.accept_hello_frame(&hello, [2; 32], None, 2).unwrap();
    let cli_sess = cli.handle_response_frame(&accept).unwrap();
    (cli_sess, srv_sess)
}

#[derive(Debug)]
struct StaticReadPolicy {
    graphs: BTreeSet<[u8; 32]>,
    epoch: u64,
}

impl GraphReadPolicy for StaticReadPolicy {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        self.graphs.contains(graph.as_bytes())
    }

    fn authority_generation(&self) -> u64 {
        self.epoch
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        DisclosureProfile::DiscloseUnauthorized
    }
}

fn graph_term(s: &str) -> GraphTerm {
    GraphTerm::typed(1, s.as_bytes().to_vec())
}

fn indexed_triple(rec: u8, graph: [u8; 32], s: &str, p: &str, o: &str) -> IndexedTriple {
    IndexedTriple {
        key: AssertionKey {
            record: [rec; 32],
            index: 0,
        },
        graph,
        subject: graph_term(s).to_bytes().unwrap(),
        predicate: graph_term(p).to_bytes().unwrap(),
        object: graph_term(o).to_bytes().unwrap(),
    }
}

/// Oracle (`ORA-WS-BINARY`): full pairwise matrix across `WireProfile` x `QosTier`
/// x `SyncState` x `InterestScope` negotiates strictly against
/// `NegotiationConfig::server_all_profiles()`, downgrades safely, strips unknown
/// capability bits, and enforces per-profile frame/scope bounds.
#[test]
fn pairwise_profile_qos_sync_scope_negotiation_matrix() {
    let mut tracker = OracleTracker::new("W2-PAIR-PROFILE-MATRIX", OracleId::OraWsBinary);

    for profile in [
        WireProfile::Thin,
        WireProfile::Standard,
        WireProfile::Rich,
        WireProfile::Server,
    ] {
        let (cli_sess, srv_sess) = negotiate_pair(profile);
        assert_eq!(cli_sess.profile(), profile);
        assert_eq!(srv_sess.profile(), profile);
        assert_eq!(cli_sess.capabilities() & !CAP_KNOWN_MASK, 0);
        assert_eq!(
            cli_sess.has_capability(CAP_FULL_REPLICA),
            matches!(profile, WireProfile::Rich | WireProfile::Server)
        );
        assert_eq!(
            cli_sess.has_capability(CAP_PREFETCH_HINTS),
            matches!(profile, WireProfile::Rich | WireProfile::Server)
        );
        assert_eq!(
            cli_sess.has_capability(CAP_GPU_COMMITS),
            profile == WireProfile::Server
        );
        assert_eq!(
            cli_sess.has_capability(CAP_STREAMING_CURSORS),
            profile == WireProfile::Server
        );

        for qos in [
            QosTier::ControlCritical,
            QosTier::StateReliable,
            QosTier::PresenceBestEffort,
            QosTier::BulkBackfill,
        ] {
            for sync_state in [
                SyncState::Live,
                SyncState::Stale,
                SyncState::OfflineAuthored,
            ] {
                let scope = InterestScope::SingleRoom("arcade".to_owned());
                let meta = FrameMetadata {
                    profile,
                    qos,
                    sync_state,
                    interest: Some(scope),
                };
                let res = cli_sess.encode_frame(
                    FrameKind::Direct,
                    0,
                    [1; 32],
                    None,
                    1,
                    1,
                    1_700_000_000_000,
                    &meta,
                    Vec::new(),
                    b"payload".to_vec(),
                );
                if profile == WireProfile::Thin && qos == QosTier::BulkBackfill {
                    assert!(
                        matches!(
                            res,
                            Err(
                                id_sync::profile_negotiation::NegotiationError::FeatureDisallowed {
                                    profile: WireProfile::Thin,
                                    feature: "bulk_backfill_qos",
                                }
                            )
                        ),
                        "expected Thin+BulkBackfill rejected, got {res:?}"
                    );
                } else {
                    let wire = res.unwrap();
                    let (decoded_frame, decoded_meta) = srv_sess.decode_frame(&wire).unwrap();
                    assert_eq!(decoded_meta.profile, profile);
                    assert_eq!(decoded_meta.qos, qos);
                    assert_eq!(decoded_meta.sync_state, sync_state);
                    assert_eq!(
                        decoded_meta.interest,
                        Some(InterestScope::SingleRoom("arcade".to_owned()))
                    );
                    assert_eq!(decoded_frame.payload.as_slice(), b"payload");
                }
            }
        }
        tracker.record_assertion();
    }

    // Strict refusal: Server-only client talking to Rich-only responder gets NoCommonProfile.
    let mut cli_strict = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(WireProfile::Server),
        false,
    )
    .unwrap();
    let mut srv_rich = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::for_profile(WireProfile::Rich),
        false,
    )
    .unwrap();
    let hello_strict = cli_strict.start_hello([1; 32], None, 1, [8; 16]).unwrap();
    assert!(matches!(
        srv_rich.accept_hello_frame(&hello_strict, [2; 32], None, 2),
        Err(id_sync::profile_negotiation::NegotiationError::NoCommonProfile)
    ));

    // Downgrade guard: [Server, Rich] with min_profile=Server refuses downgrade to Rich.
    let mut floor_cfg = NegotiationConfig::for_profile(WireProfile::Server);
    floor_cfg.offered_profiles = vec![WireProfile::Server, WireProfile::Rich];
    let mut cli_floor =
        ProfileSession::new(SessionRole::Initiator, floor_cfg.clone(), false).unwrap();
    let mut srv_floor = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::for_profile(WireProfile::Rich),
        false,
    )
    .unwrap();
    let hello_floor = cli_floor.start_hello([1; 32], None, 1, [9; 16]).unwrap();
    assert!(matches!(
        srv_floor.accept_hello_frame(&hello_floor, [2; 32], None, 2),
        Err(id_sync::profile_negotiation::NegotiationError::DowngradeRefused(_))
    ));

    // Permitted downgrade: [Server, Rich] with required_min_profile=Rich negotiates Rich cleanly.
    floor_cfg.required_min_profile = WireProfile::Rich;
    let mut cli = ProfileSession::new(SessionRole::Initiator, floor_cfg, false).unwrap();
    let mut srv = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::for_profile(WireProfile::Rich),
        false,
    )
    .unwrap();
    let hello = cli.start_hello([1; 32], None, 1, [10; 16]).unwrap();
    let (srv_sess, accept) = srv.accept_hello_frame(&hello, [2; 32], None, 2).unwrap();
    let cli_sess = cli.handle_response_frame(&accept).unwrap();
    assert_eq!(cli_sess.profile(), WireProfile::Rich);
    assert_eq!(srv_sess.profile(), WireProfile::Rich);
    assert!(!cli_sess.has_capability(CAP_GPU_COMMITS));
    tracker.record_assertion();

    // Oversized Thin payload fails closed; MultiRoom fails on Thin.
    let (thin_cli, _) = negotiate_pair(WireProfile::Thin);
    let thin_meta = FrameMetadata {
        profile: WireProfile::Thin,
        qos: QosTier::ControlCritical,
        sync_state: SyncState::Live,
        interest: Some(InterestScope::SingleRoom("arcade".to_owned())),
    };
    assert!(
        thin_cli
            .encode_frame(
                FrameKind::Direct,
                0,
                [1; 32],
                None,
                1,
                1,
                0,
                &thin_meta,
                Vec::new(),
                vec![0_u8; 2048],
            )
            .is_err()
    );
    assert!(
        InterestScope::Rooms(vec!["a".to_owned(), "b".to_owned()])
            .validate_for_profile(WireProfile::Thin)
            .is_err()
    );
    tracker.record_assertion();
    tracker.finish();
}

/// Oracle (`ORA-WS-BINARY`): `Thin` codec, `RichReplicaTracker` (prefetch + HTTPS
/// assets + `SyncState`), `Server` 2 MiB chunk reassembly (out-of-order, duplicate,
/// and tamper reject), `FlowController` backpressure, and `GpuWorkCommit` ledger work
/// coherently end-to-end.
#[test]
fn pairwise_thin_rich_server_chunk_flow_and_gpu_ledger() {
    let mut tracker = OracleTracker::new("W2-PAIR-PROFILES-E2E", OracleId::OraWsBinary);

    // 1. Thin frame encode/decode
    let thin_msg = ThinMessage::JournalHead {
        room_id: "arcade".to_owned(),
        epoch: 1,
        head_seq: 10,
        sync_state: SyncState::Live.wire(),
    };
    let thin_bytes = encode_thin_frame(
        [0x11; 32],
        1,
        1,
        1_700_000_000_000,
        QosTier::StateReliable,
        SyncState::Live,
        &thin_msg,
    )
    .unwrap();
    let (_, thin_meta, thin_dec) = decode_thin_frame(&thin_bytes).unwrap();
    assert_eq!(thin_meta.profile, WireProfile::Thin);
    assert_eq!(thin_dec, thin_msg);
    tracker.record_assertion();

    // 2. RichReplicaTracker with prefetch, HTTPS asset, and offline-authored state
    let cadence = InterpolationCadence {
        target_hz: 60,
        tick_rate_hz: 20,
        max_extrapolation_ms: 100,
        jitter_buffer_frames: 4,
    };
    let mut rich = RichReplicaTracker::new("arcade".to_owned(), cadence).unwrap();
    let env1 = RichReplicaEnvelope::new(
        "arcade".to_owned(),
        1,
        0,
        10,
        true,
        SyncState::Live,
        cadence,
        4,
        b"state-snap-10".to_vec(),
    )
    .unwrap();
    rich.apply_replica(env1).unwrap();
    let env2 = RichReplicaEnvelope::new(
        "arcade".to_owned(),
        1,
        10,
        11,
        false,
        SyncState::OfflineAuthored,
        cadence,
        5,
        b"state-delta-11".to_vec(),
    )
    .unwrap();
    rich.apply_replica(env2).unwrap();
    assert_eq!(rich.sync_state(), SyncState::OfflineAuthored);
    assert_eq!(rich.head_seq(), 11);

    rich.enqueue_prefetch(PrefetchHint {
        room_ids: vec!["lobby".to_owned()],
        cabinet_ids: vec!["cab-001".to_owned()],
        priority: 2,
    })
    .unwrap();
    assert_eq!(rich.prefetch_rooms().len(), 1);
    assert_eq!(rich.prefetch_cabinets().len(), 1);

    let asset_ok = AssetDescriptor {
        asset_id: "tileset".to_owned(),
        blake3_digest: *blake3::hash(b"png-bytes").as_bytes(),
        url: "https://cdn.example.invalid/tileset.png".to_owned(),
        byte_len: 9,
        content_type: "image/png".to_owned(),
        immutable: true,
    };
    rich.register_asset(asset_ok.clone()).unwrap();
    let mut asset_http = asset_ok;
    asset_http.asset_id = "bad".to_owned();
    asset_http.url = "http://cdn.example.invalid/tileset.png".to_owned();
    assert!(
        rich.register_asset(asset_http).is_err(),
        "http:// asset URL must be rejected"
    );
    tracker.record_assertion();

    // 3. Server 2 MiB chunk reassembly out-of-order + duplicate + tamper rejection
    let (srv_cli, _) = negotiate_pair(WireProfile::Server);
    let big_payload: Vec<u8> = (0..(2 * 1024 * 1024))
        .map(|i| u8::try_from((i * 17 + 3) % 251).unwrap())
        .collect();
    let expected_hash = *blake3::hash(&big_payload).as_bytes();
    let chunks = chunk_payload(
        &srv_cli,
        [1; 32],
        None,
        42,
        1,
        1_700_000_000_000,
        &big_payload,
        256 * 1024,
    )
    .unwrap();
    assert!(chunks.len() >= 8);

    // Tampered chunk rejected before mutating reassembled output.
    let mut tampered = chunks[0].clone();
    tampered.payload[0] ^= 0x01;
    let mut bad_rx = ChunkReassembler::new(ReassemblerLimits::default());
    assert!(bad_rx.ingest_frame(&tampered, 100).is_err());

    let mut reassembler = ChunkReassembler::new(ReassemblerLimits::default());
    let mut finished = None;
    for chunk in chunks.iter().rev() {
        if let Some(done) = reassembler.ingest_frame(chunk, 100).unwrap() {
            finished = Some(done);
        }
        // Replay duplicate chunk idempotently (while incomplete).
        if finished.is_none() {
            assert!(reassembler.ingest_frame(chunk, 100).unwrap().is_none());
        }
    }
    let stream = finished.expect("all chunks should complete stream");
    assert_eq!(stream.blake3_digest, expected_hash);
    assert_eq!(stream.data.len(), big_payload.len());
    assert_eq!(reassembler.buffered_bytes(), 0);
    tracker.record_assertion();

    // 4. FlowController backpressure pause/resume & credit accounting
    let mut fc = FlowController::new(42, 1024, 4096).unwrap();
    fc.try_consume(1024).unwrap();
    assert!(fc.try_consume(1).is_err());
    fc.apply_credit(&BackpressureCredit {
        stream_id: 42,
        grant_bytes: 512,
        pause: true,
    })
    .unwrap();
    assert!(fc.is_paused());
    assert!(fc.try_consume(1).is_err());
    fc.apply_credit(&BackpressureCredit {
        stream_id: 42,
        grant_bytes: 0,
        pause: false,
    })
    .unwrap();
    fc.try_consume(512).unwrap();
    assert_eq!(fc.total_consumed(), 1536);
    tracker.record_assertion();

    // 5. GpuWorkCommit sign/verify + monotonic replay-rejecting ledger
    let gpu_key = SigningKey::from_bytes(&[0x61; 32]);
    let mut ledger = GpuCommitLedger::new();
    let c1 = sign_gpu_commit(&gpu_key, 1, [0xAA; 32], [0xBB; 32], 3, 1, 1000).unwrap();
    let c2 = sign_gpu_commit(&gpu_key, 2, [0xAA; 32], [0xCC; 32], 3, 2, 1001).unwrap();
    verify_gpu_commit(&c1).unwrap();
    ledger.admit(&c1).unwrap();
    assert!(
        ledger.admit(&c1).is_err(),
        "replayed result_seq must be rejected"
    );
    let mut bad_c2 = c2.clone();
    bad_c2.output_digest[0] ^= 0xff;
    assert!(
        ledger.admit(&bad_c2).is_err(),
        "tampered GPU commit must be rejected"
    );
    ledger.admit(&c2).unwrap();
    tracker.record_assertion();
    tracker.finish();
}

/// Oracle (`ORA-GRAPH-QUERY`): Host A exports a `.idpack` selection via `id graph share`,
/// Host B sees missing items, unpacks cleanly, achieves identical query results, and
/// rejects a 1-bit tampered `.idpack` on clean Host C.
#[test]
fn pairwise_two_host_cli_federation_pack_exchange() {
    let mut tracker = OracleTracker::new("W2-PAIR-FEDERATION-PACK", OracleId::OraGraphQuery);
    let tmp = TempDir::new().unwrap();
    let host_a = tmp.path().join("host_a");
    let host_b = tmp.path().join("host_b");
    let host_c = tmp.path().join("host_c");
    let pack = tmp.path().join("fed.idpack");

    let ops = json!({
        "operations": [
            { "op": "node", "namespace": "fed", "name": "Arcade" },
            { "op": "node", "namespace": "fed", "name": "Warehouse" },
            { "op": "link", "from": "$0", "to": "$1", "relation": "leads_to" },
            { "op": "property", "subject": "$2", "key": "zone", "value": "backroom" }
        ]
    });
    let apply_a = run_id_cli(
        tmp.path(),
        &["graph", "--store", host_a.to_str().unwrap(), "apply"],
        Some(ops.to_string().as_bytes()),
    );
    assert_eq!(
        apply_a.exit_code, 0,
        "host_a apply failed: {}",
        apply_a.stderr
    );

    let share_q = "MATCH (a)-[e:leads_to]->(b) WHERE e.zone=\"backroom\" RETURN a, e, b";
    let match_q = "MATCH (a)-[e:leads_to]->(b) WHERE e.zone=\"backroom\" RETURN a.label AS src, b.label AS dst";
    let share = run_id_cli(
        tmp.path(),
        &[
            "graph",
            "--store",
            host_a.to_str().unwrap(),
            "share",
            "--match",
            share_q,
            "--properties",
            "--pack",
            pack.to_str().unwrap(),
            "--full",
        ],
        None,
    );
    assert_eq!(share.exit_code, 0, "host_a share failed: {}", share.stderr);
    tracker.record_assertion();

    let ref_pack = tmp.path().join("fed-ref.idpack");
    let share_ref = run_id_cli(
        tmp.path(),
        &[
            "graph",
            "--store",
            host_a.to_str().unwrap(),
            "share",
            "--match",
            share_q,
            "--properties",
            "--pack",
            ref_pack.to_str().unwrap(),
        ],
        None,
    );
    assert_eq!(
        share_ref.exit_code, 0,
        "host_a ref share failed: {}",
        share_ref.stderr
    );

    let missing_before = run_id_cli(
        tmp.path(),
        &[
            "graph",
            "--store",
            host_b.to_str().unwrap(),
            "missing",
            "--pack",
            ref_pack.to_str().unwrap(),
        ],
        None,
    );
    assert_eq!(
        missing_before.exit_code, 0,
        "host_b missing failed: {}",
        missing_before.stderr
    );
    let missing_before_json: Value = serde_json::from_str(&missing_before.stdout).unwrap();
    let missing_count = missing_before_json["hashes"].as_array().map_or(0, Vec::len);
    assert!(
        missing_count > 0,
        "empty host_b must report missing pack objects: {missing_before_json}"
    );

    let unpack_b = run_id_cli(
        tmp.path(),
        &[
            "graph",
            "--store",
            host_b.to_str().unwrap(),
            "unpack",
            pack.to_str().unwrap(),
        ],
        None,
    );
    assert_eq!(
        unpack_b.exit_code, 0,
        "host_b unpack failed: {}",
        unpack_b.stderr
    );

    let q_a = run_id_cli(
        tmp.path(),
        &[
            "graph",
            "--store",
            host_a.to_str().unwrap(),
            "match",
            match_q,
        ],
        None,
    );
    let q_b = run_id_cli(
        tmp.path(),
        &[
            "graph",
            "--store",
            host_b.to_str().unwrap(),
            "match",
            match_q,
        ],
        None,
    );
    assert_eq!(q_a.exit_code, 0);
    assert_eq!(q_b.exit_code, 0);
    assert_eq!(
        serde_json::from_str::<Value>(&q_a.stdout).unwrap(),
        serde_json::from_str::<Value>(&q_b.stdout).unwrap()
    );

    let missing_after = run_id_cli(
        tmp.path(),
        &[
            "graph",
            "--store",
            host_b.to_str().unwrap(),
            "missing",
            "--pack",
            ref_pack.to_str().unwrap(),
        ],
        None,
    );
    assert_eq!(missing_after.exit_code, 0);
    let missing_after_json: Value = serde_json::from_str(&missing_after.stdout).unwrap();
    assert_eq!(
        missing_after_json["hashes"].as_array().map(Vec::len),
        Some(0)
    );
    tracker.record_assertion();

    let mut raw = std::fs::read(&pack).unwrap();
    *raw.last_mut().unwrap() ^= 0x01;
    let bad_pack = tmp.path().join("bad.idpack");
    std::fs::write(&bad_pack, raw).unwrap();
    let unpack_c = run_id_cli(
        tmp.path(),
        &[
            "graph",
            "--store",
            host_c.to_str().unwrap(),
            "unpack",
            bad_pack.to_str().unwrap(),
        ],
        None,
    );
    assert_ne!(
        unpack_c.exit_code, 0,
        "tampered pack must be rejected on host_c"
    );
    tracker.record_assertion();
    tracker.finish();
}

/// Oracle (`ORA-ACCESS-ACL`): real `id` binary enforces `S5.16` discovery flag
/// conflicts and `ID_DHT_BOOTSTRAP` / `ID_PUBLIC_RELAY` guardrails before
/// opening any network socket.
#[test]
fn pairwise_discovery_wiring_cli_flags_and_env_guards() {
    let mut tracker = OracleTracker::new("W2-PAIR-DISCOVERY-WIRING", OracleId::OraAccessAcl);
    let tmp = TempDir::new().unwrap();

    let conflict = run_id_cli(tmp.path(), &["serve", "--gossip", "--no-gossip"], None);
    assert_ne!(conflict.exit_code, 0);
    tracker.record_assertion();

    let peers_help = run_id_cli(tmp.path(), &["peers", "--help"], None);
    assert_eq!(peers_help.exit_code, 0);
    assert!(peers_help.stdout.contains("--gossip"));
    assert!(peers_help.stdout.contains("--dht"));
    tracker.record_assertion();

    // ID_DHT_BOOTSTRAP without --dht must be rejected immediately.
    let dht_guard = Command::new(id_binary())
        .args([
            "--data-dir",
            tmp.path().join("dht_guard").to_str().unwrap(),
            "serve",
            "--ephemeral",
            "--no-relay",
            "--no-gossip",
            "--no-mdns",
        ])
        .env("ID_DHT_BOOTSTRAP", "127.0.0.1:6881")
        .env_remove("ID_PUBLIC_RELAY")
        .output()
        .unwrap();
    assert!(
        !dht_guard.status.success(),
        "ID_DHT_BOOTSTRAP without --dht must fail closed"
    );
    let stderr = String::from_utf8_lossy(&dht_guard.stderr);
    assert!(
        stderr.contains("ID_DHT_BOOTSTRAP") || stderr.contains("--dht"),
        "expected ID_DHT_BOOTSTRAP guard message, got: {stderr}"
    );
    tracker.record_assertion();

    // ID_PUBLIC_RELAY with --no-relay must be rejected immediately.
    let relay_guard = Command::new(id_binary())
        .args([
            "--data-dir",
            tmp.path().join("relay_guard").to_str().unwrap(),
            "serve",
            "--ephemeral",
            "--no-relay",
            "--no-gossip",
            "--no-mdns",
        ])
        .env("ID_PUBLIC_RELAY", "https://relay.example.invalid")
        .env_remove("ID_DHT_BOOTSTRAP")
        .output()
        .unwrap();
    assert!(
        !relay_guard.status.success(),
        "ID_PUBLIC_RELAY with --no-relay must fail closed"
    );
    tracker.record_assertion();
    tracker.finish();
}

/// Oracle (`ORA-ACCESS-ACL`): real loopback HTTP server combining `gallery_routes()`
/// (`410 Gone` + `no-store` + `GET /api/gallery/tombstones?limit=128`) and
/// `runs_routes()` with `RemoteAccessPolicy` (rejecting forwarded calls without
/// valid scoped proof, accepting once, rejecting replay).
#[cfg(feature = "web")]
#[tokio::test]
async fn pairwise_gallery_tombstones_and_remote_access_http() {
    use std::collections::BTreeMap;
    use std::sync::{Arc, RwLock};
    use std::time::{SystemTime, UNIX_EPOCH};

    use id_web::gallery::{TombstonedAnswer, gallery_routes};
    use id_web::remote_access::{
        PolicyKey, REMOTE_PROOF_HEADER, RemoteAccessPolicy, RemoteProof, RemoteScope,
    };
    use id_web::runs::{RunApps, RunManifest, RunsConfig, runs_routes};
    use id_worlds::program_bundle::{ProgramSpec, export as export_bundle};
    use id_worlds::program_gallery::Gallery;
    use id_worlds::program_gallery_admission::{
        ProgramTombstone, ReasonClass, SignedProgramTombstone, TombstoneRole,
    };
    use id_worlds::program_registry::AdmitAll;
    use id_worlds::world_session::encode_hex;

    let mut tracker = OracleTracker::new("W2-PAIR-GALLERY-REMOTE-HTTP", OracleId::OraAccessAcl);
    let author = SigningKey::from_bytes(&[0x41; 32]);
    let mallory = SigningKey::from_bytes(&[0x42; 32]);
    let bundle = export_bundle(
        b"pairwise-chess-v1".to_vec(),
        ProgramSpec {
            name: "chess",
            version: 1,
            licence: None,
            description: Some("pairwise chess"),
            categories: &["board"],
            http_fetch_sources: &[],
            level: None,
        },
        &author,
    )
    .unwrap();
    let hash = bundle.manifest().content_hash.clone();

    let dir = TempDir::new().unwrap();
    let gallery = Arc::new(RwLock::new(
        Gallery::open_dir(dir.path(), AdmitAll).unwrap(),
    ));
    gallery
        .write()
        .unwrap()
        .publish(&bundle.to_bytes())
        .unwrap();

    // Mallory's spoofed tombstone sharing content_hash must NOT 410 Bob's bundle.
    let mut spoof_id = bundle.identity();
    spoof_id.author = encode_hex(&mallory.verifying_key().to_bytes());
    let spoof_tomb = SignedProgramTombstone::sign(
        &ProgramTombstone {
            record: spoof_id,
            role: TombstoneRole::Author,
            issuer: encode_hex(&mallory.verifying_key().to_bytes()),
            seq: 1,
            issued_at: 1_800_000_001,
            reason: ReasonClass::Spam,
            note: None,
        },
        &mallory,
    )
    .unwrap();
    let spoof_res = gallery.write().unwrap().apply_tombstone(spoof_tomb);
    assert!(
        matches!(
            spoof_res,
            Err(id_worlds::program_gallery_admission::TombstoneError::IdentityMismatch { .. })
        ),
        "expected IdentityMismatch for cross-author spoof tombstone, got {spoof_res:?}"
    );

    let remote_signer = SigningKey::from_bytes(&[0x43; 32]);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let policy = Arc::new(RemoteAccessPolicy {
        keys: BTreeMap::from([(
            "ops".to_owned(),
            PolicyKey {
                verifying_key: remote_signer.verifying_key().to_bytes(),
                scopes: BTreeSet::from([RemoteScope::Runs]),
                expires_at: Some(now + 600),
            },
        )]),
        max_proof_ttl_secs: 300,
    });
    let apps: RunApps = Arc::new(BTreeMap::from([(
        "demo".to_owned(),
        serde_json::from_value::<RunManifest>(json!({
            "app": "demo",
            "version": "1.0.0",
            "client_side": [],
            "capabilities": { "required": [], "optional": [] }
        }))
        .unwrap(),
    )]));
    let router = gallery_routes()
        .with_state(Some(Arc::clone(&gallery)))
        .merge(runs_routes(
            RunsConfig::new(id_binary())
                .with_apps(apps)
                .with_remote_access(policy),
        ));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_task = tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await;
    });
    let base = format!("http://{addr}");
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .unwrap();

    // Before author's own tombstone, Bob's bundle stays 200 OK.
    let before = client
        .get(format!("{base}/api/gallery/bundles/{hash}"))
        .send()
        .await
        .unwrap();
    assert_eq!(before.status().as_u16(), 200);
    tracker.record_assertion();

    // Now apply Bob's real Author tombstone -> 410 Gone + no-store.
    let tomb = SignedProgramTombstone::sign(
        &ProgramTombstone {
            record: bundle.identity(),
            role: TombstoneRole::Author,
            issuer: encode_hex(&author.verifying_key().to_bytes()),
            seq: 1,
            issued_at: 1_800_000_002,
            reason: ReasonClass::Policy,
            note: Some("withdrawn".to_owned()),
        },
        &author,
    )
    .unwrap();
    gallery
        .write()
        .unwrap()
        .apply_tombstone(tomb.clone())
        .unwrap();

    let gone = client
        .get(format!("{base}/api/gallery/bundles/{hash}"))
        .send()
        .await
        .unwrap();
    assert_eq!(gone.status().as_u16(), 410);
    assert_eq!(
        gone.headers()
            .get(reqwest::header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("no-store")
    );
    let gone_body: TombstonedAnswer = gone.json().await.unwrap();
    assert_eq!(gone_body.tombstone, tomb);

    let list_resp = client
        .get(format!("{base}/api/gallery/tombstones?limit=128"))
        .send()
        .await
        .unwrap();
    assert_eq!(list_resp.status().as_u16(), 200);
    assert_eq!(
        list_resp
            .headers()
            .get(reqwest::header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("no-store")
    );
    let listed: Vec<SignedProgramTombstone> = list_resp.json().await.unwrap();
    assert!(listed.contains(&tomb));
    tracker.record_assertion();

    // Forwarded call without proof -> denied (401/403).
    let denied = client
        .get(format!("{base}/v1/apps/demo/manifest"))
        .header("x-forwarded-for", "203.0.113.1")
        .send()
        .await
        .unwrap();
    assert!(
        matches!(denied.status().as_u16(), 401 | 403),
        "expected 401/403 without proof, got {}",
        denied.status()
    );

    // Valid proof accepted once, replay rejected.
    let proof_hdr = RemoteProof::sign(
        &remote_signer,
        "ops".to_owned(),
        BTreeSet::from([RemoteScope::Runs]),
        [0x88; 16],
        now,
        now + 120,
    )
    .encode_header()
    .unwrap();
    let ok = client
        .get(format!("{base}/v1/apps/demo/manifest"))
        .header("x-forwarded-for", "203.0.113.1")
        .header(REMOTE_PROOF_HEADER, &proof_hdr)
        .send()
        .await
        .unwrap();
    assert_eq!(ok.status().as_u16(), 200);

    let replay = client
        .get(format!("{base}/v1/apps/demo/manifest"))
        .header("x-forwarded-for", "203.0.113.1")
        .header(REMOTE_PROOF_HEADER, &proof_hdr)
        .send()
        .await
        .unwrap();
    assert!(
        matches!(replay.status().as_u16(), 401 | 403),
        "expected replayed proof denied, got {}",
        replay.status()
    );
    tracker.record_assertion();

    server_task.abort();
    tracker.finish();
}

/// Oracle (`ORA-GRAPH-QUERY`): two-shard `GraphIndex`, `GraphIndexLiveAdapter`
/// incremental delta/retraction + revocation clearing view, `FileJournal` durability,
/// and `id-caps` `parse_wants` strict contract work cleanly together.
#[test]
fn pairwise_sharded_graph_index_live_adapter_journal_and_wants() {
    use id_core::graph::live_query::SubQuerySpec;
    use id_core::graph::live_sub_wire::{ClientFrame, Refusal, SubRegister};
    use id_store::graph_live_feed::{AuthorizedSubscription, LiveSubAuthorizer};

    struct TestAuth {
        allowed: BTreeSet<[u8; 32]>,
    }

    impl LiveSubAuthorizer for TestAuth {
        fn authorize(&self, _spec: &SubQuerySpec, proof: &[u8]) -> Option<AuthorizedSubscription> {
            if proof != b"valid-proof" {
                return None;
            }
            Some(AuthorizedSubscription {
                scope: [7; 32],
                policy: Box::new(StaticReadPolicy {
                    graphs: self.allowed.clone(),
                    epoch: 1,
                }),
                profile: Profile::INITIAL,
                max_rows: 100,
            })
        }
    }

    let mut tracker = OracleTracker::new("W2-PAIR-LIVE-JOURNAL-WANTS", OracleId::OraGraphQuery);
    let tmp = TempDir::new().unwrap();
    let g1 = [1_u8; 32];
    let g2 = [2_u8; 32];
    let shard_a = GraphIndex::open(tmp.path().join("shard_a.redb")).unwrap();
    let shard_b = GraphIndex::open(tmp.path().join("shard_b.redb")).unwrap();
    shard_a
        .rebuild([indexed_triple(1, g1, "alice", "plays", "chess")])
        .unwrap();
    shard_b
        .rebuild([indexed_triple(2, g2, "bob", "plays", "go")])
        .unwrap();

    // Baseline shard isolation: shard_a holds only g1/alice/chess; shard_b holds only g2/bob/go.
    let pat_g1 = id_store::graph_index::Pattern {
        graph: g1,
        subject: None,
        predicate: None,
        object: None,
    };
    let pat_g2 = id_store::graph_index::Pattern {
        graph: g2,
        subject: None,
        predicate: None,
        object: None,
    };
    let a_g1_init = shard_a.scan(&pat_g1, None, 16).unwrap();
    assert_eq!(a_g1_init.rows.len(), 1);
    assert_eq!(
        a_g1_init.rows[0].subject,
        graph_term("alice").to_bytes().unwrap()
    );
    assert_eq!(shard_a.scan(&pat_g2, None, 16).unwrap().rows, []);
    let b_g2_init = shard_b.scan(&pat_g2, None, 16).unwrap();
    assert_eq!(b_g2_init.rows.len(), 1);
    assert_eq!(
        b_g2_init.rows[0].subject,
        graph_term("bob").to_bytes().unwrap()
    );
    assert_eq!(
        b_g2_init.rows[0].predicate,
        graph_term("plays").to_bytes().unwrap()
    );
    assert_eq!(
        b_g2_init.rows[0].object,
        graph_term("go").to_bytes().unwrap()
    );
    assert_eq!(shard_b.scan(&pat_g1, None, 16).unwrap().rows, []);
    tracker.record_assertion();

    let mut adapter = GraphIndexLiveAdapter::new(HostConfig {
        store_epoch: 1,
        retention: 16,
        ring_cap: 8,
    });
    let session = adapter.open_session();
    let auth = TestAuth {
        allowed: BTreeSet::from([g1]),
    };
    let s = Variable::new("s").unwrap();
    let o = Variable::new("o").unwrap();
    let query = Query {
        patterns: vec![TriplePattern {
            graph: None,
            subject: Some(TermPattern::Var(s)),
            predicate: Some(TermPattern::Exact(graph_term("plays"))),
            object: Some(TermPattern::Var(o.clone())),
        }],
        projection: vec![o],
        limit: None,
        cursor: None,
    };
    let qir = SubQuerySpec::new(query.clone()).encode().unwrap();

    // Unauthorized proof refused.
    let denied = adapter
        .handle_client_bytes(
            session,
            &shard_a,
            &auth,
            &ClientFrame::Register(SubRegister {
                query_ir: qir.clone(),
                cap_proof: b"bad".to_vec(),
                resume: None,
                initial_credits: 8,
                page_rows: 16,
            })
            .encode()
            .unwrap(),
        )
        .unwrap();
    assert!(matches!(
        denied.as_slice(),
        [HostFrame::Refused {
            refusal: Refusal::Unavailable,
            ..
        }]
    ));

    // Authorized registration, insert delta, retract delta, revoke clears view.
    let reg = adapter
        .handle_client_bytes(
            session,
            &shard_a,
            &auth,
            &ClientFrame::Register(SubRegister {
                query_ir: qir,
                cap_proof: b"valid-proof".to_vec(),
                resume: None,
                initial_credits: 8,
                page_rows: 16,
            })
            .encode()
            .unwrap(),
        )
        .unwrap();
    let HostFrame::Registered { sub_id } = reg[0] else {
        panic!("expected Registered, got {reg:?}");
    };
    let mut snapshot_pages = 0usize;
    let mut saw_complete = false;
    let mut snapshot_keys = Vec::new();
    for frame in &reg[1..] {
        match frame {
            HostFrame::SnapshotPage {
                sub_id: page_sub_id,
                rows,
                complete,
                ..
            } => {
                assert_eq!(*page_sub_id, sub_id, "snapshot page sub_id mismatch");
                snapshot_pages += 1;
                if *complete {
                    saw_complete = true;
                }
                for row in rows {
                    snapshot_keys.push(decode_row_key(&row.key).unwrap());
                }
            }
            other => panic!("unexpected frame in initial registration response: {other:?}"),
        }
    }
    assert!(
        snapshot_pages >= 1,
        "expected at least one SnapshotPage, got {reg:?}"
    );
    assert!(
        saw_complete,
        "expected final SnapshotPage with complete=true, got {reg:?}"
    );
    assert_eq!(
        snapshot_keys,
        vec![vec![graph_term("chess")]],
        "adapter initial snapshot must contain only projected g1 object 'chess', got {reg:?}"
    );
    let add = shard_a
        .commit_batch(
            IndexBatch {
                triples: vec![indexed_triple(3, g1, "carol", "plays", "tetris")],
                ..IndexBatch::default()
            },
            IndexDurability::Immediate,
        )
        .unwrap();
    let add_frames = adapter.on_index_commit(&shard_a, &add).unwrap();
    let HostFrame::Delta {
        sub_id: add_sub_id,
        batch: add_batch,
        ..
    } = &add_frames.frames[0].1[0]
    else {
        panic!(
            "expected Delta frame on insert, got {:?}",
            add_frames.frames
        );
    };
    assert_eq!(*add_sub_id, sub_id, "insert delta sub_id mismatch");
    let [DeltaOp::Insert { key: add_key, .. }] = add_batch.ops.as_slice() else {
        panic!("expected single Insert delta, got {:?}", add_batch.ops);
    };
    assert_eq!(
        decode_row_key(add_key).unwrap(),
        vec![graph_term("tetris")],
        "insert delta key must decode to projected object 'tetris'"
    );
    let a_g1_after_add = shard_a.scan(&pat_g1, None, 16).unwrap();
    assert_eq!(a_g1_after_add.rows.len(), 2);
    assert_eq!(shard_a.scan(&pat_g2, None, 16).unwrap().rows, []);
    let ret = shard_a
        .commit_batch(
            IndexBatch {
                retractions: vec![RetractionEntry::assertion(
                    g1,
                    AssertionKey {
                        record: [3; 32],
                        index: 0,
                    },
                    [99; 32],
                )],
                ..IndexBatch::default()
            },
            IndexDurability::Immediate,
        )
        .unwrap();
    let ret_frames = adapter.on_index_commit(&shard_a, &ret).unwrap();
    let HostFrame::Delta {
        sub_id: ret_sub_id,
        batch: ret_batch,
        ..
    } = &ret_frames.frames[0].1[0]
    else {
        panic!(
            "expected Delta frame on retract, got {:?}",
            ret_frames.frames
        );
    };
    assert_eq!(*ret_sub_id, sub_id, "retract delta sub_id mismatch");
    let [DeltaOp::Retract { key: ret_key, .. }] = ret_batch.ops.as_slice() else {
        panic!("expected single Retract delta, got {:?}", ret_batch.ops);
    };
    assert_eq!(
        decode_row_key(ret_key).unwrap(),
        vec![graph_term("tetris")],
        "retract delta key must decode to projected object 'tetris'"
    );
    let vis_key = QueryFeed::new(&[7; 32], query, 100).vis_key();
    let revoked = adapter.revoke_vis_key(&vis_key);
    assert!(matches!(
        revoked[0].1.as_slice(),
        [HostFrame::Terminated { sub_id: id, reason: EndReason::Revoked }] if *id == sub_id
    ));
    // Post-commit/retract/revoke isolation: shard_a still has only alice/chess (zero g2 bleed)
    // and shard_b retains bob/plays/go unchanged (zero g1 bleed).
    let a_g1_final = shard_a.scan(&pat_g1, None, 16).unwrap();
    assert_eq!(a_g1_final.rows.len(), 1);
    assert_eq!(
        a_g1_final.rows[0].subject,
        graph_term("alice").to_bytes().unwrap()
    );
    assert_eq!(shard_a.scan(&pat_g2, None, 16).unwrap().rows, []);
    let b_g2_final = shard_b.scan(&pat_g2, None, 16).unwrap();
    assert_eq!(b_g2_final.rows, b_g2_init.rows);
    assert_eq!(shard_b.scan(&pat_g1, None, 16).unwrap().rows, []);
    assert!(matches!(
        adapter.handle_client_bytes(999_999, &shard_a, &auth, &[]),
        Err(LiveFeedError::UnknownSession(_))
    ));
    tracker.record_assertion();

    // FileJournal append + reopen durability check alongside shards.
    let jpath = tmp.path().join("journal.jsonl");
    let (mut journal, initial_entries) = FileJournal::open(&jpath, "world-pairwise").unwrap();
    let baseline_len = initial_entries.len();
    let entry = JournalEntry::block_recorded("peer", b"spammer", true, 1_800_000_000);
    journal.append(&entry).unwrap();
    drop(journal);
    let (_reopened, entries) = FileJournal::open(&jpath, "world-pairwise").unwrap();
    assert_eq!(entries.len(), baseline_len + 1);
    tracker.record_assertion();

    // id-caps wants contract: valid JSON accepted, duplicate key rejected.
    let ok_wants = parse_wants(r#"{"v":1,"subscribe":["world/state"]}"#);
    assert!(ok_wants.is_ok(), "valid wants rejected: {ok_wants:?}");
    assert!(
        parse_wants(r#"{"v":1,"v":1}"#).is_err(),
        "duplicate key must fail"
    );
    tracker.record_assertion();
    tracker.finish();
}
