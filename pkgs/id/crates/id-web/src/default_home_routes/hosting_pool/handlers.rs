//! Axum HTTP handlers for `/api/hosting/*` routes.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::str::FromStr;
use std::sync::PoisonError;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use id_core::connectivity::{ConnectionPathKind, validate_relay_url};
use id_sync::hosted_graph_sync::TrackedItemKind;
use id_sync::lan_ticket::endpoint_ticket_for_addr;
use id_worlds::instance_pool::{
    HostingShape, InstancePersistenceClass, LanGameHostController, LanGameRegistration,
    LanHostError, LanHostRequest, ParticipantRole, PoolError, RouteTarget,
};
use id_worlds::multi_node_session::HostAttestation;
use id_worlds::multi_transport::{AsymmetricRoutePolicy, CarrierKind};
use id_worlds::world::overload::OverloadLevel;
use iroh::{EndpointAddr, TransportAddr};
use iroh_base::SecretKey;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::AppState;
use crate::default_home_routes::NS_HOSTING_POOL;
use crate::default_home_routes::apps_common::{hex_decode, hex_encode, json_nosniff, unix_now_ms};

fn error_json(status: StatusCode, code: &str, message: impl Into<String>) -> Response {
    json_nosniff(
        status,
        json!({
            "ok": false,
            "error": code,
            "message": message.into(),
        }),
    )
}

fn parse_persistence(raw: Option<&str>, app_id: &str) -> Result<InstancePersistenceClass, String> {
    match raw
        .unwrap_or("autosaved")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "ephemeral" => Ok(InstancePersistenceClass::Ephemeral),
        "autosaved" | "auto_saved" | "auto-saved" => Ok(InstancePersistenceClass::AutoSaved {
            checkpoint_interval_secs: 60,
        }),
        "pinned" | "pinned_permanent" | "pinned-permanent" | "permanent" => {
            Ok(InstancePersistenceClass::PinnedPermanent {
                gc_pin_id: format!("pin-{app_id}"),
                lease_id: None,
            })
        }
        other => Err(format!(
            "invalid persistence class `{other}`; expected ephemeral|autosaved|pinned"
        )),
    }
}

fn parse_overload(raw: &str) -> Result<OverloadLevel, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "healthy" => Ok(OverloadLevel::Healthy),
        "warning" => Ok(OverloadLevel::Warning),
        "critical" => Ok(OverloadLevel::Critical),
        "refusing_new_work" | "refusing-new-work" => Ok(OverloadLevel::RefusingNewWork),
        other => Err(format!(
            "invalid overload level `{other}`; expected healthy|warning|critical|refusing_new_work"
        )),
    }
}

/// `GET /api/hosting/lan/games`
pub(super) async fn api_lan_games_get(State(state): State<AppState>) -> Response {
    let now = unix_now_ms();
    let hp = state
        .default_home
        .routes_state()
        .hosting_pool
        .inner
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    let games: Vec<Value> = hp
        .hosted_games
        .iter()
        .filter(|item| item.ticket.verify(Some(now)).is_ok())
        .map(|item| {
            json!({
                "instance_id": item.instance.instance_id,
                "world_id": item.instance.world_id,
                "app_id": item.instance.app_id,
                "title": item.instance.title,
                "hosting_shape": item.instance.hosting_shape.as_str(),
                "persistence": item.instance.persistence.kind_str(),
                "active_players": item.instance.active_players,
                "max_players": item.instance.max_players,
                "ticket_uri": item.ticket_uri,
                "relay_urls": item.ticket.home_relay_urls,
                "path": item.telemetry.current_path.map(ConnectionPathKind::as_str),
                "e2e_encrypted": item.telemetry.e2e_encrypted,
            })
        })
        .collect();
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "count": games.len(),
            "games": games,
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct LanHostReq {
    app_id: String,
    world_id: Option<String>,
    title: Option<String>,
    max_players: Option<u32>,
    #[serde(default)]
    relay_urls: Vec<String>,
    #[serde(default)]
    lan_addrs: Vec<String>,
    shape: Option<String>,
    persistence: Option<String>,
    ttl_secs: Option<u64>,
}

/// `POST /api/hosting/lan/host`
pub(super) async fn api_lan_host_post(
    State(state): State<AppState>,
    Json(req): Json<LanHostReq>,
) -> Response {
    let app_id = req.app_id.trim();
    if app_id.is_empty() || app_id.len() > 64 {
        return error_json(
            StatusCode::BAD_REQUEST,
            "invalid_app_id",
            "app_id must be 1..=64 chars",
        );
    }
    let ttl_secs = req.ttl_secs.unwrap_or(300);
    if ttl_secs == 0 || ttl_secs > 86_400 {
        return error_json(
            StatusCode::BAD_REQUEST,
            "invalid_ttl",
            "ttl_secs must be between 1 and 86400",
        );
    }
    for relay in &req.relay_urls {
        if let Err(err) = validate_relay_url(relay) {
            return error_json(
                StatusCode::BAD_REQUEST,
                "invalid_relay_url",
                err.to_string(),
            );
        }
    }
    let mut parsed_addrs = Vec::with_capacity(req.lan_addrs.len());
    for raw_addr in &req.lan_addrs {
        match SocketAddr::from_str(raw_addr.trim()) {
            Ok(sock) => parsed_addrs.push(sock),
            Err(err) => {
                return error_json(
                    StatusCode::BAD_REQUEST,
                    "invalid_lan_addr",
                    format!("invalid lan_addr `{raw_addr}`: {err}"),
                );
            }
        }
    }
    let shape = match HostingShape::from_str(req.shape.as_deref().unwrap_or("solo-lan")) {
        Ok(s) => s,
        Err(err) => return error_json(StatusCode::BAD_REQUEST, "invalid_shape", err),
    };
    let persistence = match parse_persistence(req.persistence.as_deref(), app_id) {
        Ok(p) => p,
        Err(err) => return error_json(StatusCode::BAD_REQUEST, "invalid_persistence", err),
    };

    let now = unix_now_ms();
    let hosted = {
        let mut hp = state
            .default_home
            .routes_state()
            .hosting_pool
            .inner
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let signing_key = hp.signing_key();
        let secret = SecretKey::from_bytes(&signing_key.to_bytes());
        let transport_addrs: Vec<TransportAddr> = if parsed_addrs.is_empty() {
            vec![TransportAddr::Ip(SocketAddr::new(
                IpAddr::V4(Ipv4Addr::LOCALHOST),
                4433,
            ))]
        } else {
            parsed_addrs
                .iter()
                .copied()
                .map(TransportAddr::Ip)
                .collect()
        };
        let ep_ticket =
            endpoint_ticket_for_addr(EndpointAddr::from_parts(secret.public(), transport_addrs));
        let world_id = req
            .world_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(
                || format!("world-{app_id}-{}", hp.hosted_games.len() + 1),
                ToOwned::to_owned,
            );
        let title = req
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(app_id)
            .to_owned();
        let reg = LanGameRegistration {
            app_id: app_id.to_owned(),
            title,
            max_players: req.max_players.unwrap_or(4).max(1),
            supports_spectators: true,
            default_persistence: persistence.clone(),
            requires_cross_world_write: false,
        };
        let mut caps = BTreeSet::new();
        caps.insert("world.read".to_owned());
        caps.insert("world.write".to_owned());
        let initial_path = if !parsed_addrs.is_empty() {
            ConnectionPathKind::LanDirect
        } else if !req.relay_urls.is_empty() {
            ConnectionPathKind::EncryptedRelay
        } else {
            ConnectionPathKind::LanDirect
        };

        let mut ctrl = LanGameHostController::from_pool(hp.hydrate_pool());
        let hosted = match ctrl.host_game_on_lan(
            LanHostRequest {
                registration: reg.clone(),
                world_id,
                journal_schema: "id.journal/v1".to_owned(),
                capabilities: caps,
                endpoint_ticket: ep_ticket,
                home_relay_urls: req.relay_urls,
                lan_addrs: parsed_addrs,
                facts_hash: crate::default_home_routes::apps_common::blake3_bytes(
                    app_id.as_bytes(),
                ),
                hosting_shape: shape,
                persistence: Some(persistence),
                ttl_ms: ttl_secs.saturating_mul(1_000),
                initial_path,
            },
            &signing_key,
            now,
        ) {
            Ok(h) => h,
            Err(LanHostError::Pool(PoolError::PoolSaturated { app_id })) => {
                return error_json(
                    StatusCode::CONFLICT,
                    "pool_saturated",
                    format!("instance pool capacity reached for `{app_id}`"),
                );
            }
            Err(err) => {
                return error_json(StatusCode::BAD_REQUEST, "lan_host_failed", err.to_string());
            }
        };

        if !hp.registrations.iter().any(|r| r.app_id == reg.app_id) {
            hp.registrations.push(reg);
        }
        hp.sync_instances_from_pool(ctrl.pool());
        hp.hosted_games.push(hosted.clone());
        hosted
    };

    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_HOSTING_POOL)
        .await
    {
        return resp;
    }

    json_nosniff(
        StatusCode::CREATED,
        json!({
            "ok": true,
            "instance": hosted.instance,
            "ticket_uri": hosted.ticket_uri,
            "telemetry": hosted.telemetry,
        }),
    )
}

/// `GET /api/hosting/pool/instances`
pub(super) async fn api_pool_instances_get(State(state): State<AppState>) -> Response {
    let hp = state
        .default_home
        .routes_state()
        .hosting_pool
        .inner
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "overload": hp.overload,
            "count": hp.instances.len(),
            "instances": hp.instances,
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct PoolRouteReq {
    app_id: String,
    role: Option<String>,
    journal_tip: Option<u64>,
}

/// `POST /api/hosting/pool/route`
pub(super) async fn api_pool_route_post(
    State(state): State<AppState>,
    Json(req): Json<PoolRouteReq>,
) -> Response {
    let app_id = req.app_id.trim();
    if app_id.is_empty() {
        return error_json(
            StatusCode::BAD_REQUEST,
            "invalid_app_id",
            "app_id must not be empty",
        );
    }
    let role = match req
        .role
        .as_deref()
        .unwrap_or("player")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "player" => ParticipantRole::Player,
        "spectator" => ParticipantRole::Spectator,
        other => {
            return error_json(
                StatusCode::BAD_REQUEST,
                "invalid_role",
                format!("invalid role `{other}`; expected player|spectator"),
            );
        }
    };
    let now = unix_now_ms();
    let target = {
        let mut hp = state
            .default_home
            .routes_state()
            .hosting_pool
            .inner
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let mut pool = hp.hydrate_pool();
        let target = match pool.route_participant(
            app_id,
            role,
            req.journal_tip.unwrap_or(0),
            now / 1_000,
            now,
        ) {
            Ok(t) => t,
            Err(err) => {
                return error_json(StatusCode::BAD_REQUEST, "route_failed", err.to_string());
            }
        };
        hp.sync_instances_from_pool(&pool);
        target
    };

    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_HOSTING_POOL)
        .await
    {
        return resp;
    }

    let route_json = match target {
        RouteTarget::LocalInstance {
            instance_id,
            world_id,
        } => {
            json!({ "target": "local_instance", "instance_id": instance_id, "world_id": world_id })
        }
        RouteTarget::SpawnedLocalInstance {
            instance_id,
            world_id,
        } => {
            json!({ "target": "spawned_local_instance", "instance_id": instance_id, "world_id": world_id })
        }
        RouteTarget::ReadReplica {
            instance_id,
            replica_host,
            freshness,
        } => json!({
            "target": "read_replica",
            "instance_id": instance_id,
            "replica_host": replica_host,
            "verified_through_sequence": freshness.verified_through_sequence,
        }),
        RouteTarget::SpilledPeer {
            app_id,
            target_host,
            ..
        } => json!({ "target": "spilled_peer", "app_id": app_id, "target_host": target_host }),
    };

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "route": route_json,
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct PoolScaleReq {
    app_id: String,
    overload: Option<String>,
    journal_tip: Option<u64>,
    #[serde(default)]
    drain_idle: bool,
    idle_advance_ms: Option<u64>,
}

/// `POST /api/hosting/pool/scale`
pub(super) async fn api_pool_scale_post(
    State(state): State<AppState>,
    Json(req): Json<PoolScaleReq>,
) -> Response {
    let app_id = req.app_id.trim();
    if app_id.is_empty() {
        return error_json(
            StatusCode::BAD_REQUEST,
            "invalid_app_id",
            "app_id must not be empty",
        );
    }
    let parsed_overload = match req.overload.as_deref() {
        Some(raw) => match parse_overload(raw) {
            Ok(lvl) => Some(lvl),
            Err(err) => return error_json(StatusCode::BAD_REQUEST, "invalid_overload", err),
        },
        None => None,
    };

    let now = unix_now_ms();
    let (decisions, drained_json, remaining_count) = {
        let mut hp = state
            .default_home
            .routes_state()
            .hosting_pool
            .inner
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let mut pool = hp.hydrate_pool();
        if let Some(lvl) = parsed_overload {
            pool.set_overload_level(lvl);
        }
        let decisions =
            pool.evaluate_scaling(app_id, req.journal_tip.unwrap_or(0), now / 1_000, now);
        let drained_list = if req.drain_idle {
            let effective_now = now.saturating_add(req.idle_advance_ms.unwrap_or(0));
            pool.drain_idle(effective_now)
        } else {
            Vec::new()
        };
        hp.sync_instances_from_pool(&pool);
        let drained_json: Vec<Value> = drained_list
            .into_iter()
            .map(|(id, hook)| json!({ "instance_id": id, "checkpoint_hook": hook }))
            .collect();
        (decisions, drained_json, hp.instances.len())
    };

    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_HOSTING_POOL)
        .await
    {
        return resp;
    }

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "decisions": decisions,
            "drained": drained_json,
            "remaining_instances": remaining_count,
        }),
    )
}

/// `GET /api/hosting/sync/custody`
pub(super) async fn api_sync_custody_get(State(state): State<AppState>) -> Response {
    let hp = state
        .default_home
        .routes_state()
        .hosting_pool
        .inner
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    let summary = hp.sync_coordinator.summary();
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "binding_id": hp.sync_coordinator.binding_id(),
            "hosted_url": hp.sync_coordinator.hosted_url(),
            "summary": {
                "saved": summary.saved,
                "pending": summary.pending,
                "accepted": summary.accepted,
                "retained-until": summary.retained_until,
                "refused": summary.refused,
                "outbox_len": summary.outbox_len,
            },
            "records": hp.sync_coordinator.all_custody(),
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct SyncTriggerReq {
    item_id: Option<String>,
    payload: Option<String>,
    backup_manifest_hex: Option<String>,
    ack_peer: Option<String>,
    retain_until_ms: Option<u64>,
}

/// `POST /api/hosting/sync/trigger`
pub(super) async fn api_sync_trigger_post(
    State(state): State<AppState>,
    Json(req): Json<SyncTriggerReq>,
) -> Response {
    let now = unix_now_ms();
    let updated_record = {
        let mut hp = state
            .default_home
            .routes_state()
            .hosting_pool
            .inner
            .write()
            .unwrap_or_else(PoisonError::into_inner);

        let mut staged = hp.sync_coordinator.clone();
        let ack_peer = req
            .ack_peer
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let manifest_hex = req
            .backup_manifest_hex
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let item_id = req
            .item_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let record = match (manifest_hex, item_id) {
            (Some(_), Some(_)) => {
                return error_json(
                    StatusCode::BAD_REQUEST,
                    "ambiguous_sync_item",
                    "provide either item_id or backup_manifest_hex, not both",
                );
            }
            (Some(manifest_hex), None) => {
                let Some(bytes) = hex_decode(manifest_hex) else {
                    return error_json(
                        StatusCode::BAD_REQUEST,
                        "invalid_manifest_digest",
                        "backup_manifest_hex must be valid hex",
                    );
                };
                let Ok(digest): Result<[u8; 32], _> = bytes.try_into() else {
                    return error_json(
                        StatusCode::BAD_REQUEST,
                        "invalid_manifest_digest",
                        "backup_manifest_hex must decode to 32 bytes",
                    );
                };
                let base = staged.enqueue_backup_manifest(digest, now);
                if base.kind != TrackedItemKind::BackupManifest {
                    return error_json(
                        StatusCode::BAD_REQUEST,
                        "item_kind_mismatch",
                        "backup_manifest_hex collides with an existing non-manifest sync item",
                    );
                }
                let after_ack = if let Some(peer) = ack_peer {
                    let Some(acked) = staged.mark_backup_manifest_accepted(digest, peer, now)
                    else {
                        return error_json(
                            StatusCode::BAD_REQUEST,
                            "ack_refused",
                            "backup manifest acceptance was refused for this item",
                        );
                    };
                    acked
                } else {
                    base
                };
                if let Some(until) = req.retain_until_ms {
                    let Some(retained) = staged.record_retention_commitment_for_kind(
                        &after_ack.item_id,
                        TrackedItemKind::BackupManifest,
                        ack_peer.unwrap_or("hosted.local"),
                        until,
                        now,
                    ) else {
                        return error_json(
                            StatusCode::BAD_REQUEST,
                            "invalid_retention",
                            "retain_until_ms requires an accepted item and a monotonic future timestamp",
                        );
                    };
                    retained
                } else {
                    after_ack
                }
            }
            (None, Some(item_id)) => {
                let payload_bytes = req.payload.as_deref().unwrap_or("").as_bytes().to_vec();
                let base = staged.commit_and_queue(item_id, payload_bytes, now);
                if base.kind != TrackedItemKind::GraphEvent {
                    return error_json(
                        StatusCode::BAD_REQUEST,
                        "item_kind_mismatch",
                        "item_id collides with an existing non-graph-event sync item",
                    );
                }
                let after_ack = if let Some(peer) = ack_peer {
                    let Some(acked) = staged.record_p2p_frontier_ack(item_id, peer, 1, now) else {
                        return error_json(
                            StatusCode::BAD_REQUEST,
                            "ack_refused",
                            "graph event peer acknowledgement was refused for this item",
                        );
                    };
                    acked
                } else {
                    base
                };
                if let Some(until) = req.retain_until_ms {
                    let Some(retained) = staged.record_retention_commitment_for_kind(
                        &after_ack.item_id,
                        TrackedItemKind::GraphEvent,
                        ack_peer.unwrap_or("hosted.local"),
                        until,
                        now,
                    ) else {
                        return error_json(
                            StatusCode::BAD_REQUEST,
                            "invalid_retention",
                            "retain_until_ms requires an accepted item and a monotonic future timestamp",
                        );
                    };
                    retained
                } else {
                    after_ack
                }
            }
            (None, None) => {
                return error_json(
                    StatusCode::BAD_REQUEST,
                    "missing_sync_item",
                    "provide either `item_id` or `backup_manifest_hex`",
                );
            }
        };

        // All validations and custody transitions succeeded: commit atomically.
        hp.sync_coordinator = staged;
        Some(record)
    };

    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_HOSTING_POOL)
        .await
    {
        return resp;
    }

    let summary = {
        let hp = state
            .default_home
            .routes_state()
            .hosting_pool
            .inner
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        hp.sync_coordinator.summary()
    };

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "record": updated_record,
            "summary": {
                "saved": summary.saved,
                "pending": summary.pending,
                "accepted": summary.accepted,
                "retained-until": summary.retained_until,
                "refused": summary.refused,
                "outbox_len": summary.outbox_len,
            },
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct MultiNodeAttestReq {
    attestation: HostAttestation,
    #[serde(default)]
    pin_host_label: Option<String>,
}

/// `POST /api/hosting/multi-node/attest`
pub(super) async fn api_multi_node_attest_post(
    State(state): State<AppState>,
    Json(req): Json<MultiNodeAttestReq>,
) -> Response {
    let now = unix_now_ms();
    let att = req.attestation;

    {
        let mut hp = state
            .default_home
            .routes_state()
            .hosting_pool
            .inner
            .write()
            .unwrap_or_else(PoisonError::into_inner);

        let pin_label = req
            .pin_host_label
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        // Stage verification on a cloned CrossHostTrustStore BEFORE mutating any
        // in-memory trust policy or pinned_hosts list (atomic fail-closed).
        let mut staged_store = hp.multi_node_router.trust_store().clone();
        if let Some(label) = pin_label
            && let Err(err) = staged_store.policy_mut().pin_host(att.host_key, label)
        {
            return error_json(StatusCode::BAD_REQUEST, "invalid_host_key", err.to_string());
        }
        if let Err(err) = staged_store.verify_attestation(&att, now) {
            return error_json(
                StatusCode::FORBIDDEN,
                "attestation_refused",
                err.to_string(),
            );
        }

        // Verification succeeded against server wall-clock: commit pin + watermark atomically.
        if let Some(label) = pin_label {
            if let Err(err) = hp
                .multi_node_router
                .trust_store_mut()
                .policy_mut()
                .pin_host(att.host_key, label)
            {
                return error_json(StatusCode::BAD_REQUEST, "invalid_host_key", err.to_string());
            }
            let key_hex = hex_encode(&att.host_key);
            hp.pinned_hosts.retain(|p| p.host_key_hex != key_hex);
            hp.pinned_hosts.push(super::PersistedPinnedHost {
                host_key_hex: key_hex,
                label: label.to_owned(),
            });
        }
        if let Err(err) = hp
            .multi_node_router
            .trust_store_mut()
            .verify_attestation(&att, now)
        {
            return error_json(
                StatusCode::FORBIDDEN,
                "attestation_refused",
                err.to_string(),
            );
        }

        // Register independent per-world authority if not already present.
        let _ = hp.multi_node_router.register_world_authority(
            att.world_id.clone(),
            att.host_key,
            att.cross_world_write_allowed,
            AsymmetricRoutePolicy {
                min_carrier: CarrierKind::Https,
                read_carrier: CarrierKind::Https,
                write_carrier: CarrierKind::Https,
            },
        );
        hp.verified_attestations.push(att.clone());
    }

    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_HOSTING_POOL)
        .await
    {
        return resp;
    }

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "world_id": att.world_id,
            "host_key": hex_encode(&att.host_key),
            "epoch": att.epoch,
            "cross_world_write_allowed": att.cross_world_write_allowed,
        }),
    )
}

/// `GET /api/hosting/multi-node/sessions`
pub(super) async fn api_multi_node_sessions_get(State(state): State<AppState>) -> Response {
    let hp = state
        .default_home
        .routes_state()
        .hosting_pool
        .inner
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    let worlds: Vec<Value> = hp
        .multi_node_router
        .worlds()
        .into_iter()
        .map(|w| {
            json!({
                "world_id": w.world_id,
                "host_key": hex_encode(&w.host_key),
                "cross_world_write_allowed": w.cross_world_write_allowed,
                "min_carrier": w.route_policy.min_carrier,
            })
        })
        .collect();
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "world_count": worlds.len(),
            "attestation_count": hp.verified_attestations.len(),
            "delivered_cross_world_effects": hp.multi_node_router.delivered_effects().len(),
            "worlds": worlds,
        }),
    )
}
