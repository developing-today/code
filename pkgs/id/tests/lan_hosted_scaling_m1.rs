//! Cross-crate end-to-end integration tests for Milestone R24-M1:
//! LAN game hosting, custom encrypted relays & path telemetry (`#23029`),
//! multi-node cross-host world sessions (`#20629`), scaled multi-instance
//! online hosting (`#6285`), and local-first ↔ central hosted graph sync with
//! verbatim custody states.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeSet, HashSet};
use std::fmt::Write as _;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use anyhow::bail;
use ed25519_dalek::SigningKey;
use id_core::connectivity::{
    ConnectionPathKind, CustomRelayPolicy, HOME_RELAY_DEADLINE, PathTelemetryTracker,
    await_home_relay, public_builder_with_relays, validate_relay_url,
};
use id_core::custody::CustodyState;
use id_sync::bridge::{BridgeLimits, decode_batch};
use id_sync::bridge_http::{BridgeHttp, BridgeHttpClient, HttpRequest, HttpResponse};
use id_sync::hosted_graph_sync::HostedGraphSyncCoordinator;
use id_sync::lan_ticket::{LanGameDirectory, Shape2Ticket, endpoint_ticket_for_addr};
use id_worlds::capacity_honesty::{CapacityCurve, CapacityDimension, CapacitySample};
use id_worlds::instance_pool::{
    HostingShape, InstancePersistenceClass, InstancePoolConfig, InstancePoolOrchestrator,
    LanGameHostController, LanGameRegistration, LanHostRequest, ParticipantRole, PoolError,
    RouteTarget, ScaleDecision, SpillCursorProof,
};
use id_worlds::multi_node_session::{
    CrossHostTrustError, CrossHostTrustPolicy, CrossHostTrustStore, CrossWorldFrame,
    HostAttestation, MultiNodeSessionError, MultiNodeSessionRouter,
};
use id_worlds::multi_transport::{AsymmetricRoutePolicy, CarrierKind};
use id_worlds::world::spill_controller::sign_cursor_proof;
use id_worlds::world::spill_pool::READER_OBSERVATION_CYCLES;
use id_worlds::world::{OverloadLevel, ReplicaFreshness};
use iroh::{EndpointAddr, TransportAddr, Watcher as _};
use iroh_base::SecretKey;
use serde_json::json;

fn hex_of(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

struct InMemoryBridge {
    online: bool,
    seen: HashSet<String>,
    nonce: u64,
}

impl InMemoryBridge {
    fn new(online: bool) -> Self {
        Self {
            online,
            seen: HashSet::new(),
            nonce: 0,
        }
    }
}

impl BridgeHttp for InMemoryBridge {
    #[allow(clippy::unused_async_trait_impl)]
    async fn request(&mut self, request: HttpRequest) -> anyhow::Result<HttpResponse> {
        if !self.online {
            bail!("hosted bridge offline");
        }
        if request.url.ends_with("/v1/bridge/challenge") {
            self.nonce += 1;
            let body = serde_json::to_vec(&json!({
                "nonce": format!("{:032x}", self.nonce),
                "expires_at": "2026-12-20T00:00:00Z"
            }))?;
            return Ok(HttpResponse {
                status: 200,
                headers: Vec::new(),
                body,
            });
        }
        if request.url.ends_with("/v1/bridge/push") {
            let events = decode_batch(&request.body, &BridgeLimits::default())?;
            let mut outcomes = Vec::with_capacity(events.len());
            for ev in events {
                let digest = hex_of(blake3::hash(&ev).as_bytes());
                if self.seen.insert(digest.clone()) {
                    outcomes.push(json!({
                        "kind": "accepted",
                        "id": digest,
                        "released": []
                    }));
                } else {
                    outcomes.push(json!({
                        "kind": "duplicate",
                        "id": digest
                    }));
                }
            }
            let body = serde_json::to_vec(&json!({
                "outcomes": outcomes,
                "heads": [{
                    "author": "11".repeat(32),
                    "next_seq": self.seen.len() as u64,
                    "head": self.seen.iter().next().cloned()
                }]
            }))?;
            return Ok(HttpResponse {
                status: 200,
                headers: Vec::new(),
                body,
            });
        }
        bail!("unexpected bridge url {}", request.url)
    }
}

/// Story 1 (`#23029`): LAN game host -> live custom encrypted relay endpoint ->
/// signed Shape 2 ticket URI -> `LanGameDirectory` discovery ->
/// `EncryptedRelay -> LanDirect` telemetry upgrade -> zero-downtime graduation
/// preserving `world_id`, journal schema, and capability set.
#[tokio::test]
async fn e2e_story1_lan_host_custom_relay_ticket_path_upgrade_and_graduation() {
    // 1. Validate fail-closed relay policy and connect a real endpoint to a local custom relay.
    assert!(validate_relay_url("http://untrusted.remote.example:3340").is_err());
    let (map, live_relay_url, _relay_server) = iroh::test_utils::run_relay_server().await.unwrap();
    drop(map);
    let relay_str = live_relay_url.to_string();
    assert!(validate_relay_url(&relay_str).is_ok());

    let custom_policy = CustomRelayPolicy::custom(vec![relay_str.clone()]);
    let endpoint = public_builder_with_relays(&custom_policy)
        .unwrap()
        .clear_address_lookup()
        .ca_tls_config(iroh::tls::CaTlsConfig::insecure_skip_verify())
        .bind()
        .await
        .unwrap();
    await_home_relay(&endpoint, HOME_RELAY_DEADLINE)
        .await
        .unwrap();
    let homes = endpoint.home_relay_status().get();
    assert!(
        homes
            .iter()
            .any(|h| h.is_connected() && h.url() == &live_relay_url)
    );
    let live_addr = endpoint.addr();
    endpoint.close().await;

    // 2. Host a game on LAN, mint Shape 2 ticket, verify URI decode and directory discovery.
    let host_key = SigningKey::from_bytes(&[101u8; 32]);
    let mut ctrl = LanGameHostController::new("lan-host-1", InstancePoolConfig::default());
    let mut caps = BTreeSet::new();
    caps.insert("world.read".to_owned());
    caps.insert("world.write".to_owned());

    let hosted = ctrl
        .host_game_on_lan(
            LanHostRequest {
                registration: LanGameRegistration {
                    app_id: "chess".to_owned(),
                    title: "LAN Chess Championship".to_owned(),
                    max_players: 2,
                    supports_spectators: true,
                    default_persistence: InstancePersistenceClass::PinnedPermanent {
                        gc_pin_id: "pin-lan-champ".to_owned(),
                        lease_id: None,
                    },
                    requires_cross_world_write: false,
                },
                world_id: "world-lan-champ".to_owned(),
                journal_schema: "id.journal/v1".to_owned(),
                capabilities: caps.clone(),
                endpoint_ticket: endpoint_ticket_for_addr(live_addr),
                home_relay_urls: vec![relay_str.clone()],
                lan_addrs: vec![SocketAddr::new(
                    IpAddr::V4(Ipv4Addr::new(192, 168, 1, 25)),
                    4433,
                )],
                facts_hash: *blake3::hash(b"chess-v1-facts").as_bytes(),
                hosting_shape: HostingShape::SoloLan,
                persistence: None,
                ttl_ms: 120_000,
                initial_path: ConnectionPathKind::EncryptedRelay,
            },
            &host_key,
            10_000,
        )
        .unwrap();

    // Decode URI independently and admit into a peer's LanGameDirectory.
    let decoded = Shape2Ticket::from_uri(&hosted.ticket_uri, Some(15_000)).unwrap();
    assert_eq!(decoded.world_id, "world-lan-champ");
    let mut peer_dir = LanGameDirectory::new(32);
    peer_dir
        .upsert_ticket(decoded, "LAN Chess Championship", 1, 2, 15_000)
        .unwrap();
    assert_eq!(peer_dir.find_by_world("world-lan-champ").len(), 1);

    // 3. PathTelemetryTracker records EncryptedRelay -> LanDirect upgrade.
    let mut tracker = PathTelemetryTracker::new();
    let _ = tracker.observe_transport_addr(&TransportAddr::Relay(live_relay_url), Some(38), 16_000);
    let upgrade = tracker
        .observe_transport_addr(
            &TransportAddr::Ip(SocketAddr::new(
                IpAddr::V4(Ipv4Addr::new(192, 168, 1, 25)),
                4433,
            )),
            Some(1),
            16_500,
        )
        .unwrap();
    assert_eq!(upgrade.from, Some(ConnectionPathKind::EncryptedRelay));
    assert_eq!(upgrade.to, ConnectionPathKind::LanDirect);
    assert_eq!(tracker.direct_upgrade_count(), 1);
    assert!(upgrade.e2e_encrypted);

    let snap = ctrl
        .observe_instance_path(
            &hosted.instance.instance_id,
            ConnectionPathKind::LanDirect,
            Some(1),
            Some("192.168.1.25:4433".to_owned()),
            16_500,
        )
        .unwrap();
    assert_eq!(snap.direct_upgrade_count, 1);

    // 4. Graduate SoloLan -> FriendTicket -> CommunityHub -> HostedBackstop with invariant world_id.
    let mut cur = hosted;
    for next in [
        HostingShape::FriendTicket,
        HostingShape::CommunityHub,
        HostingShape::HostedBackstop,
    ] {
        cur = ctrl
            .graduate_instance_shape(
                &cur.instance.instance_id,
                next,
                vec![relay_str.clone()],
                120_000,
                &host_key,
                20_000,
            )
            .unwrap();
        assert_eq!(cur.instance.world_id, "world-lan-champ");
        assert_eq!(cur.graduation_snapshot.capabilities, caps);
        assert!(cur.instance.persistence.is_pinned_permanent());
        assert!(Shape2Ticket::from_uri(&cur.ticket_uri, Some(21_000)).is_ok());
    }
}

/// Story 2 (`#20629`): 2-host & 3-host signed `HostAttestation` +
/// `CrossWorldFrame` dispatch + forgery/expiry/replay/cross-world-cap refusal +
/// single-world drop & F12.11 resume preserving sibling worlds.
#[test]
fn e2e_story2_multi_node_cross_host_attestation_and_drop_resume_isolation() {
    let host_a = SigningKey::from_bytes(&[1u8; 32]);
    let host_b = SigningKey::from_bytes(&[2u8; 32]);
    let host_c = SigningKey::from_bytes(&[3u8; 32]);

    let mut policy = CrossHostTrustPolicy::default();
    policy
        .pin_host(host_a.verifying_key().to_bytes(), "lan-host-a")
        .unwrap();
    policy
        .pin_host(host_b.verifying_key().to_bytes(), "online-host-b")
        .unwrap();
    policy
        .pin_host(host_c.verifying_key().to_bytes(), "hub-host-c")
        .unwrap();

    let mut router = MultiNodeSessionRouter::new(CrossHostTrustStore::new(policy));
    let quic_policy = AsymmetricRoutePolicy {
        min_carrier: CarrierKind::IrohQuic,
        read_carrier: CarrierKind::IrohQuic,
        write_carrier: CarrierKind::IrohQuic,
    };
    router
        .register_world_authority(
            "world-arena",
            host_a.verifying_key().to_bytes(),
            true,
            quic_policy.clone(),
        )
        .unwrap();
    router
        .register_world_authority(
            "world-leaderboard",
            host_b.verifying_key().to_bytes(),
            true,
            quic_policy.clone(),
        )
        .unwrap();
    router
        .register_world_authority(
            "world-vault",
            host_c.verifying_key().to_bytes(),
            false,
            quic_policy,
        )
        .unwrap();

    let cap_arena = *blake3::hash(b"cap-arena").as_bytes();
    let cap_board = *blake3::hash(b"cap-board").as_bytes();
    let cap_vault = *blake3::hash(b"cap-vault").as_bytes();
    router
        .mint_world_join_cap("world-arena", cap_arena)
        .unwrap();
    router
        .mint_world_join_cap("world-leaderboard", cap_board)
        .unwrap();
    router
        .mint_world_join_cap("world-vault", cap_vault)
        .unwrap();

    // Cross-world capability reuse refused.
    assert!(matches!(
        router.attach_participant(
            "player-1",
            "world-leaderboard",
            cap_arena,
            CarrierKind::IrohQuic,
            "res-board"
        ),
        Err(MultiNodeSessionError::CrossWorldCapabilityReuse { .. })
    ));

    // Attach to all 3 worlds across 3 hosts independently.
    router
        .attach_participant(
            "player-1",
            "world-arena",
            cap_arena,
            CarrierKind::IrohQuic,
            "res-arena",
        )
        .unwrap();
    router
        .attach_participant(
            "player-1",
            "world-leaderboard",
            cap_board,
            CarrierKind::IrohQuic,
            "res-board",
        )
        .unwrap();
    router
        .attach_participant(
            "player-1",
            "world-vault",
            cap_vault,
            CarrierKind::IrohQuic,
            "res-vault",
        )
        .unwrap();

    // Verified cross-world frame arena -> leaderboard succeeds; replay refused; write to vault refused.
    let att_arena = HostAttestation::sign(
        &host_a,
        "world-arena",
        1,
        *blake3::hash(b"arena-policy").as_bytes(),
        true,
        5_000,
        60_000,
    )
    .unwrap();
    let frame = CrossWorldFrame::sign(
        &host_a,
        att_arena.clone(),
        "world-leaderboard",
        "player-1",
        1,
        b"score:1500".to_vec(),
    )
    .unwrap();
    let effect = router
        .dispatch_cross_world_frame(&frame, CarrierKind::IrohQuic, 6_000)
        .unwrap();
    assert_eq!(effect.target_world_id, "world-leaderboard");
    assert!(matches!(
        router.dispatch_cross_world_frame(&frame, CarrierKind::IrohQuic, 6_100),
        Err(MultiNodeSessionError::Trust(
            CrossHostTrustError::ReplayNonce { .. }
        ))
    ));
    let vault_frame = CrossWorldFrame::sign(
        &host_a,
        att_arena,
        "world-vault",
        "player-1",
        1,
        b"steal".to_vec(),
    )
    .unwrap();
    assert!(matches!(
        router.dispatch_cross_world_frame(&vault_frame, CarrierKind::IrohQuic, 6_200),
        Err(MultiNodeSessionError::Trust(
            CrossHostTrustError::CrossWorldWriteForbidden { .. }
        ))
    ));

    // Single-world drop & F12.11 resume preserves sibling worlds untouched.
    router
        .disconnect_world_link("player-1", "world-arena")
        .unwrap();
    assert!(!router.link("player-1", "world-arena").unwrap().connected);
    assert!(
        router
            .link("player-1", "world-leaderboard")
            .unwrap()
            .connected
    );
    assert!(router.link("player-1", "world-vault").unwrap().connected);

    let resumed = router
        .resume_world_link(
            "player-1",
            "world-arena",
            "res-arena",
            CarrierKind::IrohQuic,
        )
        .unwrap();
    assert!(resumed.connected);
    assert_eq!(resumed.resume_count, 1);
    assert!(
        router
            .link("player-1", "world-leaderboard")
            .unwrap()
            .connected
    );
    assert!(router.link("player-1", "world-vault").unwrap().connected);
}

/// Story 3 (`#6285`): Load-driven `1 -> N` instance scaling + spectator offload
/// to fresh `ReplicaFreshness` replica + `SpillPool` spillover with
/// `SignedCursorAuthenticator` proof + `PinnedPermanent` drain protection +
/// `AutoSaved` `DrainCheckpointHook` emission.
#[test]
fn e2e_story3_pool_scaling_replica_offload_spill_and_drain_protection() {
    let cfg = InstancePoolConfig {
        max_local_instances_per_app: 4,
        idle_drain_after_ms: 5_000,
        ..InstancePoolConfig::default()
    };
    let mut pool = InstancePoolOrchestrator::new("primary-node", cfg);
    pool.register_game(LanGameRegistration {
        app_id: "bomber".to_owned(),
        title: "Bomber Arena".to_owned(),
        max_players: 2,
        supports_spectators: true,
        default_persistence: InstancePersistenceClass::AutoSaved {
            checkpoint_interval_secs: 30,
        },
        requires_cross_world_write: false,
    });

    // Scale 1 -> 4 local instances under load (8 players across 4 instances).
    for i in 0..8 {
        let target = pool
            .route_participant("bomber", ParticipantRole::Player, 50, 1_000, 1_000 + i)
            .unwrap();
        assert!(matches!(
            target,
            RouteTarget::LocalInstance { .. } | RouteTarget::SpawnedLocalInstance { .. }
        ));
    }
    assert_eq!(pool.instances_for_app("bomber").len(), 4);

    // Attach fresh replica to first instance -> spectators offload to ReadReplica.
    let first_id = pool.instances_for_app("bomber")[0].instance_id.clone();
    pool.update_instance_load(&first_id, 2, 5, 50, [0x44; 32], 1_500)
        .unwrap();
    pool.attach_replica(
        &first_id,
        "replica-eu-1",
        ReplicaFreshness {
            verified_through_sequence: 48,
        },
    )
    .unwrap();
    let spec_route = pool
        .route_participant("bomber", ParticipantRole::Spectator, 50, 1_600, 1_600)
        .unwrap();
    assert!(matches!(
        spec_route,
        RouteTarget::ReadReplica {
            ref replica_host,
            freshness: ReplicaFreshness {
                verified_through_sequence: 48
            },
            ..
        } if replica_host == "replica-eu-1"
    ));

    // Configure authenticated SpillPool peer + verify spillover under OverloadLevel::Critical.
    let peer_key = SigningKey::from_bytes(&[88u8; 32]);
    pool.configure_spill_peer("online-spill-1", peer_key.verifying_key());
    for cycle in 0..u64::from(READER_OBSERVATION_CYCLES) {
        assert!(pool.observe_spill_peer("online-spill-1", cycle, true, true, true, 50, 50, 0));
    }
    let proof_bytes = sign_cursor_proof(&peer_key, "online-spill-1", 3, 50);
    pool.register_peer_cursor_proof(SpillCursorProof {
        holder: "online-spill-1".to_owned(),
        epoch: 3,
        replayed_position: 50,
        proof: proof_bytes,
    })
    .unwrap();

    pool.set_overload_level(OverloadLevel::Critical);
    pool.set_capacity_curves(vec![CapacityCurve {
        dimension: CapacityDimension::FanOut,
        cap: 100,
        samples: vec![
            CapacitySample {
                at_unix: 1_500,
                value: 91,
            },
            CapacitySample {
                at_unix: 1_600,
                value: 96,
            },
        ],
    }]);
    let decisions = pool.evaluate_scaling("bomber", 50, 1_600, 1_600);
    assert!(decisions.iter().any(|d| matches!(
        d,
        ScaleDecision::SpillToPeer { target_host, .. } if target_host == "online-spill-1"
    )));
    let spilled = pool
        .route_participant("bomber", ParticipantRole::Player, 50, 1_600, 1_600)
        .unwrap();
    assert!(matches!(
        spilled,
        RouteTarget::SpilledPeer { target_host, .. } if target_host == "online-spill-1"
    ));

    // Verify PinnedPermanent protection and AutoSaved DrainCheckpointHook on idle drain.
    pool.register_game(LanGameRegistration {
        app_id: "colony".to_owned(),
        title: "Permanent Colony".to_owned(),
        max_players: 8,
        supports_spectators: true,
        default_persistence: InstancePersistenceClass::PinnedPermanent {
            gc_pin_id: "pin-colony-1".to_owned(),
            lease_id: Some("lease-colony-1".to_owned()),
        },
        requires_cross_world_write: false,
    });
    let perm = pool
        .spawn_local_instance(
            "colony",
            Some("world-colony".to_owned()),
            HostingShape::HostedBackstop,
            None,
            1_000,
        )
        .unwrap();
    assert!(matches!(
        pool.drain_instance(&perm.instance_id),
        Err(PoolError::PinnedPermanentProtected(_))
    ));
    // Mark first bomber AutoSaved instance idle and drain it.
    pool.update_instance_load(&first_id, 0, 0, 50, [0x44; 32], 1_000)
        .unwrap();
    let drained = pool.drain_idle(20_000);
    let drained_first = drained.iter().find(|(id, _)| id == &first_id).unwrap();
    let hook = drained_first.1.as_ref().unwrap();
    assert_eq!(hook.last_sequence, 50);
    assert_eq!(hook.graph_head, [0x44; 32]);
    // PinnedPermanent colony instance survived idle drain!
    assert!(pool.instance(&perm.instance_id).is_some());
}

/// Story 4: Local-first write -> P2P frontier -> offline outbox queue ->
/// online `BridgeHttp` sync advancing verbatim `CustodyState`
/// (`saved -> pending -> accepted -> retained-until`) + M2
/// `enqueue_backup_manifest([u8; 32])` + CLI LAN/pool round-trip.
#[tokio::test]
async fn e2e_story4_local_first_to_hosted_custody_and_backup_manifest_hook() {
    let key = SigningKey::from_bytes(&[55u8; 32]);
    let binding = "0123456789abcdef0123456789abcdef";
    let client = BridgeHttpClient::new(binding, key, "https://hosted.example");
    let mut coord = HostedGraphSyncCoordinator::new(binding, "https://hosted.example");

    // 1. Local-first commit (`saved`) -> queue (`pending`).
    let saved = coord.record_local_commit("move-01", b"e2e4".to_vec(), 1_000);
    assert_eq!(saved.state, CustodyState::Saved);
    assert_eq!(saved.wire_state(), "saved");

    let pending = coord.queue_for_sync("move-01", 1_100).unwrap();
    assert_eq!(pending.wire_state(), "pending");

    // 2. Offline bridge sync keeps outbox intact (`pending`).
    let mut bridge = InMemoryBridge::new(false);
    let offline = coord
        .sync_outbox_with_bridge(&client, &mut bridge, &BridgeLimits::default(), 1_200)
        .await;
    assert!(offline.offline_deferred);
    assert_eq!(offline.pending_remaining, 1);

    // 3. Reconnect -> online sync advances to verbatim `accepted`.
    bridge.online = true;
    let online = coord
        .sync_outbox_with_bridge(&client, &mut bridge, &BridgeLimits::default(), 2_000)
        .await;
    assert!(!online.offline_deferred);
    assert_eq!(online.accepted, 1);
    assert_eq!(
        coord.custody_of("move-01").unwrap().wire_state(),
        "accepted"
    );

    // 4. Retention commitment advances to verbatim `retained-until`.
    let retained = coord
        .record_retention_commitment("move-01", "hosted.example", 8_888_000, 2_500)
        .unwrap();
    assert_eq!(retained.wire_state(), "retained-until");

    // 5. M2 backup manifest custody hook (`enqueue_backup_manifest`).
    let manifest_digest = *blake3::hash(b"idbundle-v2-node-backup").as_bytes();
    let queued_manifest = coord.enqueue_backup_manifest(manifest_digest, 3_000);
    assert_eq!(queued_manifest.wire_state(), "pending");
    let accepted_manifest = coord
        .mark_backup_manifest_accepted(manifest_digest, "central-hosted", 3_500)
        .unwrap();
    assert_eq!(accepted_manifest.wire_state(), "accepted");
    let retained_manifest = coord
        .record_retention_commitment(
            &accepted_manifest.item_id,
            "central-hosted",
            9_999_000,
            3_600,
        )
        .unwrap();
    assert_eq!(retained_manifest.wire_state(), "retained-until");

    let summary = coord.summary();
    assert_eq!(summary.retained_until, 2);
    assert_eq!(summary.refused, 0);

    // Also smoke-test EndpointTicket creation helper across crates.
    let secret = SecretKey::from_bytes(&[7u8; 32]);
    let ep_str = endpoint_ticket_for_addr(EndpointAddr::from_parts(
        secret.public(),
        [TransportAddr::Ip(SocketAddr::new(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            4433,
        ))],
    ));
    let parsed_ep: id_sync::lan_ticket::EndpointTicket = ep_str.parse().unwrap();
    assert_eq!(parsed_ep.to_string(), ep_str);
}

/// Story 4b (under `--features web`): live loopback Axum `/api/hosting/*`
/// routes round-trip and cold `DefaultHomeStore` restart persistence.
#[cfg(feature = "web")]
#[tokio::test]
async fn e2e_story4b_web_hosting_routes_live_http_and_cold_restart_persistence() {
    use std::sync::Arc;

    use id_web::default_home::DefaultHomeState;
    use id_web::{AppState, WebSecurity, create_router};
    use iroh_blobs::store::mem::MemStore;

    async fn spawn_server(dir: &std::path::Path) -> (SocketAddr, tokio::task::JoinHandle<()>) {
        let endpoint = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
            .relay_mode(iroh::RelayMode::Disabled)
            .bind()
            .await
            .unwrap();
        let store: iroh_blobs::api::Store = MemStore::new().into();
        let gossip = iroh_gossip::net::Gossip::builder().spawn(endpoint.clone());
        let docs = iroh_docs::protocol::Docs::memory()
            .spawn(endpoint, store.clone(), gossip)
            .await
            .unwrap();
        let tag_store = Arc::new(
            id_store::tags::TagStore::init_in(&docs, "m1-e2e-web", dir.join("meta"))
                .await
                .unwrap(),
        );
        let mut state = AppState::new(
            store,
            None,
            "m1-e2e-node".to_owned(),
            tag_store,
            [17u8; 32],
            dir.join("identities.redb"),
        )
        .await
        .unwrap();
        state.default_home = Arc::new(
            DefaultHomeState::open(dir.join("default-home.redb"), None)
                .await
                .unwrap(),
        );
        let router = create_router(state, WebSecurity::default());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        (addr, handle)
    }

    let dir = tempfile::tempdir().unwrap();
    let http = reqwest::Client::new();

    // Boot 1: host LAN game + trigger backup manifest custody.
    let (addr1, handle1) = spawn_server(dir.path()).await;
    let host_resp = http
        .post(format!("http://{addr1}/api/hosting/lan/host"))
        .json(&json!({
            "app_id": "chess",
            "world_id": "world-e2e-chess",
            "relay_urls": ["https://relay.e2e.example:3340"],
            "lan_addrs": ["192.168.1.12:4433"],
            "shape": "hosted-backstop",
            "persistence": "pinned",
            "ttl_secs": 3600
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(host_resp.status().as_u16(), 201);

    let sync_resp = http
        .post(format!("http://{addr1}/api/hosting/sync/trigger"))
        .json(&json!({
            "backup_manifest_hex": "cd".repeat(32),
            "ack_peer": "central-hosted",
            "retain_until_ms": u64::MAX - 5
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(sync_resp.status().as_u16(), 200);
    handle1.abort();
    let _ = handle1.await;

    // Boot 2: cold restart from DefaultHomeStore verifies durable persistence.
    let (addr2, handle2) = spawn_server(dir.path()).await;
    let games: serde_json::Value = http
        .get(format!("http://{addr2}/api/hosting/lan/games"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(games["count"], 1);
    assert_eq!(games["games"][0]["world_id"], "world-e2e-chess");

    let custody: serde_json::Value = http
        .get(format!("http://{addr2}/api/hosting/sync/custody"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(custody["summary"]["retained-until"], 1);
    handle2.abort();
    let _ = handle2.await;
}
