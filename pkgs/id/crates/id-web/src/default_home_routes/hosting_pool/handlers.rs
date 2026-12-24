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
use id_core::game_persistence::{InstancePersistencePolicy, validate_identifier};
use id_sync::hosted_graph_sync::TrackedItemKind;
use id_sync::lan_ticket::endpoint_ticket_for_addr;
use id_worlds::instance_persistence::assert_policy_ownership_invariant;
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
use crate::default_home_routes::apps_common::{hex_decode, hex_encode, json_nosniff, unix_now_ms};
use crate::default_home_routes::{NS_HOSTING_POOL, NS_PERSISTENCE_BACKUP};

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
#[serde(deny_unknown_fields)]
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
    #[serde(default)]
    auto_create_persistence: bool,
}

fn hosting_class_to_policy(class: &InstancePersistenceClass) -> InstancePersistencePolicy {
    match class {
        InstancePersistenceClass::Ephemeral => InstancePersistencePolicy::default_ephemeral(),
        InstancePersistenceClass::AutoSaved { .. } => InstancePersistencePolicy::AutoSaved {
            autosave_every_ticks: 30,
            autosave_interval_ms: 15_000,
            keep_latest_checkpoints: 5,
            keep_replay: true,
            backup_to_hosted: true,
            retention_grace_ms: 60_000,
        },
        InstancePersistenceClass::PinnedPermanent { .. } => {
            InstancePersistencePolicy::PinnedPermanent {
                pin_reason: "lan-host-pinned".to_owned(),
                pinned_by: [0x01_u8; 32],
                preserve_full_replay: true,
                preserve_all_checkpoints: true,
                replicate_to_hosted: true,
            }
        }
    }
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
    if req.auto_create_persistence {
        if let Err(err) = validate_identifier("app_id", app_id) {
            return error_json(
                StatusCode::BAD_REQUEST,
                "invalid_identifier",
                err.to_string(),
            );
        }
        if let Some(raw_wid) = req
            .world_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && let Err(err) = validate_identifier("world_id", raw_wid)
        {
            return error_json(
                StatusCode::BAD_REQUEST,
                "invalid_identifier",
                err.to_string(),
            );
        }
        let policy_preview = hosting_class_to_policy(&persistence);
        if let Err(err) = assert_policy_ownership_invariant(&policy_preview) {
            return error_json(
                StatusCode::BAD_REQUEST,
                "ownership_invariant",
                err.to_string(),
            );
        }
        let has_store = state
            .default_home
            .routes_state()
            .persistence_backup
            .inner
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .store
            .is_some();
        if !has_store {
            return error_json(
                StatusCode::SERVICE_UNAVAILABLE,
                "store_unavailable",
                "persistence store unavailable",
            );
        }
    }

    let now = unix_now_ms();
    let (hosted, persistence_created, hp_delta) = {
        let mut hp = state
            .default_home
            .routes_state()
            .hosting_pool
            .inner
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let seq_before = hp.next_instance_seq;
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
                persistence: Some(persistence.clone()),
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

        let inserted_reg_app_id =
            (!hp.registrations.iter().any(|r| r.app_id == reg.app_id)).then(|| {
                let reg_app_id = reg.app_id.clone();
                hp.registrations.push(reg);
                reg_app_id
            });
        hp.sync_instances_from_pool(ctrl.pool());
        hp.hosted_games.push(hosted.clone());
        let hp_delta = LanHostDelta {
            seq_before,
            seq_after: hp.next_instance_seq,
            inserted_reg_app_id,
            created_instance_id: hosted.instance.instance_id.clone(),
        };

        let created_persistence = if req.auto_create_persistence {
            let policy = hosting_class_to_policy(&persistence);
            let pb_guard = state
                .default_home
                .routes_state()
                .persistence_backup
                .inner
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            let Some(store) = &pb_guard.store else {
                apply_hp_rollback(&mut hp, &hp_delta);
                return error_json(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "store_unavailable",
                    "persistence store unavailable",
                );
            };
            if let Err(err) = store.create_instance(
                &hosted.instance.instance_id,
                &hosted.instance.app_id,
                &hosted.instance.world_id,
                policy,
                1,
                now.max(1),
            ) {
                apply_hp_rollback(&mut hp, &hp_delta);
                return match err {
                    id_store::instance_persistence::GamePersistenceStoreError::InstanceAlreadyExists(
                        ref id,
                    ) => error_json(
                        StatusCode::CONFLICT,
                        "instance_already_exists",
                        format!("instance `{id}` already exists"),
                    ),
                    other => error_json(
                        StatusCode::BAD_REQUEST,
                        "persistence_create_failed",
                        other.to_string(),
                    ),
                };
            }
            true
        } else {
            false
        };
        (hosted, created_persistence, hp_delta)
    };

    // Ordered two-namespace persistence (not single-transaction cross-namespace ACID):
    // flush NS_PERSISTENCE_BACKUP first so NS_HOSTING_POOL never references an
    // unpersisted instance on disk. If either flush fails, apply targeted
    // compensating rollback strictly to this request's delta (preserving any
    // unrelated concurrent mutations in both namespaces), and attempt a
    // best-effort rollback persist if the first namespace was already flushed
    // and the fresh instance was actually removed.
    if persistence_created
        && let Err(resp) = state
            .default_home
            .persist_route_namespace(NS_PERSISTENCE_BACKUP)
            .await
    {
        rollback_lan_host_in_memory(&state, &hp_delta, persistence_created);
        return resp;
    }
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_HOSTING_POOL)
        .await
    {
        let removed_pb = rollback_lan_host_in_memory(&state, &hp_delta, persistence_created);
        if removed_pb
            && state
                .default_home
                .persist_route_namespace(NS_PERSISTENCE_BACKUP)
                .await
                .is_err()
        {
            tracing::error!(
                instance_id = %hosted.instance.instance_id,
                "best-effort rollback persist of NS_PERSISTENCE_BACKUP failed after NS_HOSTING_POOL persist error"
            );
        }
        return resp;
    }

    json_nosniff(
        StatusCode::CREATED,
        json!({
            "ok": true,
            "instance": hosted.instance,
            "ticket_uri": hosted.ticket_uri,
            "telemetry": hosted.telemetry,
            "persistence_created": persistence_created,
        }),
    )
}

/// Exact single-request mutation delta captured by `api_lan_host_post` for
/// targeted compensating rollback that leaves concurrent mutations intact.
#[derive(Debug, Clone)]
pub(super) struct LanHostDelta {
    pub(super) seq_before: u64,
    pub(super) seq_after: u64,
    pub(super) inserted_reg_app_id: Option<String>,
    pub(super) created_instance_id: String,
}

fn apply_hp_rollback(hp: &mut super::HostingPoolInner, delta: &LanHostDelta) {
    hp.hosted_games
        .retain(|g| g.instance.instance_id != delta.created_instance_id);
    hp.instances
        .retain(|i| i.instance_id != delta.created_instance_id);
    if let Some(reg_app_id) = &delta.inserted_reg_app_id {
        let still_used = hp.instances.iter().any(|i| i.app_id == *reg_app_id)
            || hp
                .hosted_games
                .iter()
                .any(|g| g.instance.app_id == *reg_app_id);
        if !still_used {
            hp.registrations.retain(|r| r.app_id != *reg_app_id);
        }
    }
    if hp.next_instance_seq == delta.seq_after {
        hp.next_instance_seq = delta.seq_before;
    }
}

/// Roll back only `delta` from `hosting_pool` and, if `created_persistence` is
/// `true`, remove the matching unmodified instance from `GamePersistenceStore`.
/// Returns `true` iff the `GamePersistenceStore` row was actually removed.
pub(super) fn rollback_lan_host_in_memory(
    state: &AppState,
    delta: &LanHostDelta,
    created_persistence: bool,
) -> bool {
    let mut hp = state
        .default_home
        .routes_state()
        .hosting_pool
        .inner
        .write()
        .unwrap_or_else(PoisonError::into_inner);
    apply_hp_rollback(&mut hp, delta);

    if !created_persistence {
        return false;
    }
    let pb_guard = state
        .default_home
        .routes_state()
        .persistence_backup
        .inner
        .write()
        .unwrap_or_else(PoisonError::into_inner);
    let Some(store) = &pb_guard.store else {
        return false;
    };
    match store.delete_fresh_instance(&delta.created_instance_id) {
        Ok(removed) => {
            if !removed {
                tracing::warn!(
                    instance_id = %delta.created_instance_id,
                    "skipped GamePersistenceStore rollback because instance was concurrently modified or already removed"
                );
            }
            removed
        }
        Err(err) => {
            tracing::error!(
                instance_id = %delta.created_instance_id,
                error = %err,
                "failed to roll back fresh instance from GamePersistenceStore after persist failure"
            );
            false
        }
    }
}

fn parse_path_kind(raw: &str) -> Result<ConnectionPathKind, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "lan_direct" | "lan-direct" => Ok(ConnectionPathKind::LanDirect),
        "wan_direct_hole_punched" | "wan-direct-hole-punched" | "wan_direct" => {
            Ok(ConnectionPathKind::WanDirectHolePunched)
        }
        "encrypted_relay" | "encrypted-relay" | "relay" => Ok(ConnectionPathKind::EncryptedRelay),
        other => Err(format!(
            "invalid path `{other}`; expected lan_direct|wan_direct_hole_punched|encrypted_relay"
        )),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LanTelemetryReq {
    instance_id: String,
    target_shape: Option<String>,
    relay_urls: Option<Vec<String>>,
    ttl_secs: Option<u64>,
    path: Option<String>,
    rtt_ms: Option<u64>,
    remote_addr: Option<String>,
}

/// `POST /api/hosting/lan/telemetry`
pub(super) async fn api_lan_telemetry_post(
    State(state): State<AppState>,
    Json(req): Json<LanTelemetryReq>,
) -> Response {
    let instance_id = req.instance_id.trim();
    if instance_id.is_empty() {
        return error_json(
            StatusCode::BAD_REQUEST,
            "invalid_instance_id",
            "instance_id must not be empty",
        );
    }
    if req.path.is_none() && req.target_shape.is_none() {
        return error_json(
            StatusCode::BAD_REQUEST,
            "missing_telemetry_action",
            "provide `path` and/or `target_shape`",
        );
    }
    let parsed_path = match req.path.as_deref() {
        Some(raw) => match parse_path_kind(raw) {
            Ok(p) => Some(p),
            Err(err) => return error_json(StatusCode::BAD_REQUEST, "invalid_path", err),
        },
        None => None,
    };
    let parsed_shape = match req.target_shape.as_deref() {
        Some(raw) => match HostingShape::from_str(raw) {
            Ok(s) => Some(s),
            Err(err) => return error_json(StatusCode::BAD_REQUEST, "invalid_shape", err),
        },
        None => None,
    };
    let ttl_secs = req.ttl_secs.unwrap_or(300);
    if parsed_shape.is_some() && (ttl_secs == 0 || ttl_secs > 86_400) {
        return error_json(
            StatusCode::BAD_REQUEST,
            "invalid_ttl",
            "ttl_secs must be between 1 and 86400",
        );
    }
    if let Some(relays) = &req.relay_urls {
        for relay in relays {
            if let Err(err) = validate_relay_url(relay) {
                return error_json(
                    StatusCode::BAD_REQUEST,
                    "invalid_relay_url",
                    err.to_string(),
                );
            }
        }
    }

    let now = unix_now_ms();
    let updated_hosted = {
        let mut hp = state
            .default_home
            .routes_state()
            .hosting_pool
            .inner
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let signing_key = hp.signing_key();
        let mut ctrl = hp.hydrate_lan_controller();

        if let Some(path_kind) = parsed_path
            && let Err(err) = ctrl.observe_instance_path(
                instance_id,
                path_kind,
                req.rtt_ms,
                req.remote_addr.clone(),
                now,
            )
        {
            return match err {
                LanHostError::HostedInstanceNotFound(id) => error_json(
                    StatusCode::NOT_FOUND,
                    "hosted_instance_not_found",
                    format!("hosted LAN game instance `{id}` not found"),
                ),
                other => error_json(
                    StatusCode::BAD_REQUEST,
                    "telemetry_failed",
                    other.to_string(),
                ),
            };
        }

        if let Some(target_shape) = parsed_shape {
            let relays = req.relay_urls.clone().unwrap_or_else(|| {
                ctrl.hosted_game(instance_id)
                    .map(|g| g.ticket.home_relay_urls.clone())
                    .unwrap_or_default()
            });
            if let Err(err) = ctrl.graduate_instance_shape(
                instance_id,
                target_shape,
                relays,
                ttl_secs.saturating_mul(1_000),
                &signing_key,
                now,
            ) {
                return match err {
                    LanHostError::HostedInstanceNotFound(id) => error_json(
                        StatusCode::NOT_FOUND,
                        "hosted_instance_not_found",
                        format!("hosted LAN game instance `{id}` not found"),
                    ),
                    LanHostError::InvalidRelayUrl(e) => {
                        error_json(StatusCode::BAD_REQUEST, "invalid_relay_url", e.to_string())
                    }
                    other => error_json(
                        StatusCode::BAD_REQUEST,
                        "graduation_failed",
                        other.to_string(),
                    ),
                };
            }
        }

        let Some(updated) = ctrl.hosted_game(instance_id).cloned() else {
            return error_json(
                StatusCode::NOT_FOUND,
                "hosted_instance_not_found",
                format!("hosted LAN game instance `{instance_id}` not found"),
            );
        };
        hp.sync_instances_from_pool(ctrl.pool());
        if let Some(slot) = hp
            .hosted_games
            .iter_mut()
            .find(|g| g.instance.instance_id == instance_id)
        {
            *slot = updated.clone();
        }
        updated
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
            "instance_id": updated_hosted.instance.instance_id,
            "instance": updated_hosted.instance,
            "ticket_uri": updated_hosted.ticket_uri,
            "telemetry": updated_hosted.telemetry,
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
#[serde(deny_unknown_fields)]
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
#[serde(deny_unknown_fields)]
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
        if !drained_list.is_empty() {
            let drained_ids: BTreeSet<&str> =
                drained_list.iter().map(|(id, _)| id.as_str()).collect();
            hp.hosted_games
                .retain(|g| !drained_ids.contains(g.instance.instance_id.as_str()));
        }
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

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PoolLoadReq {
    instance_id: String,
    active_players: Option<u32>,
    active_spectators: Option<u32>,
    last_sequence: Option<u64>,
    graph_head_hex: Option<String>,
    #[serde(default)]
    drain: bool,
}

/// `POST /api/hosting/pool/load`
pub(super) async fn api_pool_load_post(
    State(state): State<AppState>,
    Json(req): Json<PoolLoadReq>,
) -> Response {
    let instance_id = req.instance_id.trim();
    if instance_id.is_empty() {
        return error_json(
            StatusCode::BAD_REQUEST,
            "invalid_instance_id",
            "instance_id must not be empty",
        );
    }
    let has_load_update = req.active_players.is_some()
        || req.active_spectators.is_some()
        || req.last_sequence.is_some()
        || req.graph_head_hex.is_some();
    if !has_load_update && !req.drain {
        return error_json(
            StatusCode::BAD_REQUEST,
            "missing_load_action",
            "provide load fields and/or `drain: true`",
        );
    }
    let parsed_head = match req.graph_head_hex.as_deref() {
        Some(raw) => {
            let Some(bytes) = hex_decode(raw.trim()) else {
                return error_json(
                    StatusCode::BAD_REQUEST,
                    "invalid_graph_head",
                    "graph_head_hex must be valid 64-char hex",
                );
            };
            let Ok(arr) = <[u8; 32]>::try_from(bytes) else {
                return error_json(
                    StatusCode::BAD_REQUEST,
                    "invalid_graph_head",
                    "graph_head_hex must decode to 32 bytes",
                );
            };
            Some(arr)
        }
        None => None,
    };

    let now = unix_now_ms();
    let (updated_inst, checkpoint_hook, remaining_count) = {
        let mut hp = state
            .default_home
            .routes_state()
            .hosting_pool
            .inner
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let mut pool = hp.hydrate_pool();
        let Some(existing) = pool.instance(instance_id).cloned() else {
            return error_json(
                StatusCode::NOT_FOUND,
                "instance_not_found",
                format!("instance `{instance_id}` not found"),
            );
        };

        if has_load_update
            && let Err(err) = pool.update_instance_load(
                instance_id,
                req.active_players.unwrap_or(existing.active_players),
                req.active_spectators.unwrap_or(existing.active_spectators),
                req.last_sequence.unwrap_or(existing.last_sequence),
                parsed_head.unwrap_or(existing.graph_head),
                now,
            )
        {
            return error_json(
                StatusCode::BAD_REQUEST,
                "load_update_failed",
                err.to_string(),
            );
        }

        let (updated_inst, hook) = if req.drain {
            match pool.drain_instance(instance_id) {
                Ok(h) => (None, h),
                Err(PoolError::PinnedPermanentProtected(id)) => {
                    return error_json(
                        StatusCode::CONFLICT,
                        "pinned_permanent_protected",
                        format!("instance `{id}` is pinned permanent and cannot be drained"),
                    );
                }
                Err(PoolError::InstanceNotFound(id)) => {
                    return error_json(
                        StatusCode::NOT_FOUND,
                        "instance_not_found",
                        format!("instance `{id}` not found"),
                    );
                }
                Err(err) => {
                    return error_json(StatusCode::BAD_REQUEST, "drain_failed", err.to_string());
                }
            }
        } else {
            (pool.instance(instance_id).cloned(), None)
        };

        hp.sync_instances_from_pool(&pool);
        if req.drain {
            hp.hosted_games
                .retain(|g| g.instance.instance_id != instance_id);
        }
        (updated_inst, hook, hp.instances.len())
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
            "instance_id": instance_id,
            "drained": req.drain,
            "checkpoint_hook": checkpoint_hook,
            "instance": updated_inst,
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
#[serde(deny_unknown_fields)]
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
#[serde(deny_unknown_fields)]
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod serde_deny_unknown_fields_tests {
    use super::*;

    #[test]
    fn hosting_pool_request_payloads_reject_unknown_fields() {
        assert!(
            serde_json::from_str::<LanHostReq>(
                r#"{"app_id":"a1","extra_field":true}"#
            )
            .is_err()
        );
        assert!(
            serde_json::from_str::<LanTelemetryReq>(
                r#"{"instance_id":"i1","extra_field":1}"#
            )
            .is_err()
        );
        assert!(
            serde_json::from_str::<PoolRouteReq>(
                r#"{"app_id":"a1","extra_field":"x"}"#
            )
            .is_err()
        );
        assert!(
            serde_json::from_str::<PoolScaleReq>(
                r#"{"app_id":"a1","extra_field":true}"#
            )
            .is_err()
        );
        assert!(
            serde_json::from_str::<PoolLoadReq>(
                r#"{"instance_id":"i1","extra_field":0}"#
            )
            .is_err()
        );
        assert!(
            serde_json::from_str::<SyncTriggerReq>(
                r#"{"item_id":"x","extra_field":true}"#
            )
            .is_err()
        );
        assert!(
            serde_json::from_str::<MultiNodeAttestReq>(
                r#"{"attestation":{},"extra_field":true}"#
            )
            .is_err()
        );
    }
}
