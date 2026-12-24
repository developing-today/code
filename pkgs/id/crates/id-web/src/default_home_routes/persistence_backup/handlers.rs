//! Axum HTTP handlers for `/api/instances/*` (lifecycle policy, epoch-fenced
//! auto-save checkpoints, and deterministic replay capture/verification/seek).

use std::sync::PoisonError;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use base64::Engine as _;
use id_core::content_id::raw_content_id;
use id_core::game_persistence::{
    GamePersistenceError, InstancePersistencePolicy, ReplayFrame, ReplayHeader, validate_identifier,
};
use id_store::instance_persistence::{GamePersistenceStore, GamePersistenceStoreError};
use id_worlds::instance_persistence::assert_policy_ownership_invariant;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::AppState;
use crate::default_home_routes::NS_PERSISTENCE_BACKUP;
use crate::default_home_routes::apps_common::{hex_decode, hex_encode, json_nosniff, unix_now_ms};

use super::MAX_AUTOSAVE_PAYLOAD_BYTES;

pub(super) fn error_json(status: StatusCode, code: &str, message: impl Into<String>) -> Response {
    json_nosniff(
        status,
        json!({
            "ok": false,
            "error": code,
            "message": message.into(),
        }),
    )
}

fn check_id(field: &'static str, raw: &str) -> Option<Response> {
    validate_identifier(field, raw).err().map(|err| {
        error_json(
            StatusCode::BAD_REQUEST,
            "invalid_identifier",
            err.to_string(),
        )
    })
}

fn store_unavailable() -> Response {
    error_json(
        StatusCode::SERVICE_UNAVAILABLE,
        "store_unavailable",
        "persistence store unavailable",
    )
}

fn with_store_read<T>(
    state: &AppState,
    f: impl FnOnce(&GamePersistenceStore) -> Result<T, Box<Response>>,
) -> Result<T, Box<Response>> {
    let guard = state
        .default_home
        .routes_state()
        .persistence_backup
        .inner
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    let Some(store) = &guard.store else {
        return Err(Box::new(store_unavailable()));
    };
    f(store)
}

fn with_store_write<T>(
    state: &AppState,
    f: impl FnOnce(&GamePersistenceStore) -> Result<T, Box<Response>>,
) -> Result<T, Box<Response>> {
    let guard = state
        .default_home
        .routes_state()
        .persistence_backup
        .inner
        .write()
        .unwrap_or_else(PoisonError::into_inner);
    let Some(store) = &guard.store else {
        return Err(Box::new(store_unavailable()));
    };
    f(store)
}

fn parse_policy(
    raw: Option<&str>,
    pin_reason: Option<&str>,
    keep_latest: Option<u32>,
) -> Result<InstancePersistencePolicy, String> {
    match raw
        .unwrap_or("autosaved")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "ephemeral" => Ok(InstancePersistencePolicy::default_ephemeral()),
        "autosaved" | "auto_saved" | "auto-saved" => Ok(InstancePersistencePolicy::AutoSaved {
            autosave_every_ticks: 30,
            autosave_interval_ms: 15_000,
            keep_latest_checkpoints: keep_latest.unwrap_or(5).max(1),
            keep_replay: true,
            backup_to_hosted: true,
            retention_grace_ms: 60_000,
        }),
        "pinned" | "pinned_permanent" | "pinned-permanent" | "permanent" => {
            let reason = pin_reason
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "pin_reason is required for pinned_permanent policy".to_owned())?;
            Ok(InstancePersistencePolicy::PinnedPermanent {
                pin_reason: reason.to_owned(),
                pinned_by: [0x01_u8; 32],
                preserve_full_replay: true,
                preserve_all_checkpoints: true,
                replicate_to_hosted: true,
            })
        }
        other => Err(format!(
            "invalid policy `{other}`; expected ephemeral|autosaved|pinned_permanent"
        )),
    }
}

pub(super) fn map_store_err(err: &GamePersistenceStoreError) -> Response {
    match err {
        GamePersistenceStoreError::InstanceNotFound(id) => error_json(
            StatusCode::NOT_FOUND,
            "instance_not_found",
            format!("instance `{id}` not found"),
        ),
        GamePersistenceStoreError::InstanceAlreadyExists(id) => error_json(
            StatusCode::CONFLICT,
            "instance_already_exists",
            format!("instance `{id}` already exists"),
        ),
        GamePersistenceStoreError::ReplayNotInitialized(id) => error_json(
            StatusCode::NOT_FOUND,
            "replay_not_initialized",
            format!("replay not initialized for `{id}`"),
        ),
        GamePersistenceStoreError::Contract(GamePersistenceError::StaleWriteEpoch {
            presented,
            active,
        }) => error_json(
            StatusCode::CONFLICT,
            "stale_write_lease_epoch",
            format!("stale write_lease_epoch {presented} (active {active})"),
        ),
        GamePersistenceStoreError::Contract(GamePersistenceError::StaleCheckpointSeq {
            presented,
            latest,
        }) => error_json(
            StatusCode::CONFLICT,
            "stale_checkpoint_seq",
            format!("stale checkpoint seq {presented} (latest {latest})"),
        ),
        GamePersistenceStoreError::Contract(GamePersistenceError::DemotionNotAuthorized {
            from,
            to,
        }) => error_json(
            StatusCode::CONFLICT,
            "demotion_not_authorized",
            format!("demotion from `{from}` to `{to}` requires explicit allow_demotion and reason"),
        ),
        GamePersistenceStoreError::Contract(GamePersistenceError::EmptyAutosavePayload) => {
            error_json(
                StatusCode::BAD_REQUEST,
                "empty_payload",
                "autosave payload must not be empty",
            )
        }
        GamePersistenceStoreError::Contract(GamePersistenceError::AutosavePayloadTooLarge {
            ..
        }) => error_json(
            StatusCode::PAYLOAD_TOO_LARGE,
            "payload_too_large",
            err.to_string(),
        ),
        GamePersistenceStoreError::Contract(
            GamePersistenceError::ReplayDuplicateOrFork { .. }
            | GamePersistenceError::ReplaySequenceGap { .. }
            | GamePersistenceError::ReplayKeyframeDigestMismatch { .. }
            | GamePersistenceError::ReplaySegmentMismatch { .. },
        ) => error_json(
            StatusCode::CONFLICT,
            "replay_integrity_error",
            err.to_string(),
        ),
        other => error_json(
            StatusCode::BAD_REQUEST,
            "persistence_error",
            other.to_string(),
        ),
    }
}

pub(super) async fn persist_namespace(state: &AppState) -> Option<Response> {
    state
        .default_home
        .persist_route_namespace(NS_PERSISTENCE_BACKUP)
        .await
        .err()
}

#[derive(Debug, Deserialize)]
pub(super) struct CreateInstanceReq {
    instance_id: String,
    app_id: String,
    world_id: Option<String>,
    policy: Option<String>,
    pin_reason: Option<String>,
    keep_latest_checkpoints: Option<u32>,
    write_lease_epoch: Option<u64>,
}

/// `POST /api/instances`
pub(super) async fn api_instances_create(
    State(state): State<AppState>,
    Json(req): Json<CreateInstanceReq>,
) -> Response {
    if let Some(resp) = check_id("instance_id", &req.instance_id) {
        return resp;
    }
    if let Some(resp) = check_id("app_id", &req.app_id) {
        return resp;
    }
    let world_id = req
        .world_id
        .unwrap_or_else(|| format!("world-{}", req.app_id));
    if let Some(resp) = check_id("world_id", &world_id) {
        return resp;
    }
    let policy = match parse_policy(
        req.policy.as_deref(),
        req.pin_reason.as_deref(),
        req.keep_latest_checkpoints,
    ) {
        Ok(p) => p,
        Err(msg) => return error_json(StatusCode::BAD_REQUEST, "invalid_policy", msg),
    };
    if let Err(err) = assert_policy_ownership_invariant(&policy) {
        return error_json(
            StatusCode::BAD_REQUEST,
            "ownership_invariant",
            err.to_string(),
        );
    }
    let epoch = req.write_lease_epoch.unwrap_or(1);
    let now = unix_now_ms().max(1);

    let created = match with_store_write(&state, |store| {
        store
            .create_instance(&req.instance_id, &req.app_id, &world_id, policy, epoch, now)
            .map_err(|err| Box::new(map_store_err(&err)))
    }) {
        Ok(rec) => rec,
        Err(resp) => return *resp,
    };
    if let Some(resp) = persist_namespace(&state).await {
        return resp;
    }
    json_nosniff(
        StatusCode::CREATED,
        json!({ "ok": true, "instance": created }),
    )
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct ListInstancesQuery {
    summary: Option<String>,
}

/// `GET /api/instances` (optional `?summary=1` adds autosave/replay counts and `latest_checkpoint_seq`)
pub(super) async fn api_instances_list(
    State(state): State<AppState>,
    Query(query): Query<ListInstancesQuery>,
) -> Response {
    let include_summary = query
        .summary
        .as_deref()
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    match with_store_read(&state, |store| {
        let instances = store
            .list_instances()
            .map_err(|err| Box::new(map_store_err(&err)))?;
        if !include_summary {
            return Ok(json_nosniff(
                StatusCode::OK,
                json!({ "ok": true, "count": instances.len(), "instances": instances }),
            ));
        }
        let mut enriched = Vec::with_capacity(instances.len());
        for inst in instances {
            let autosaves = store
                .list_autosaves(&inst.instance_id)
                .map_err(|err| Box::new(map_store_err(&err)))?;
            let latest_checkpoint_seq = autosaves.iter().map(|c| c.seq).max();
            let replay_frame_count = store
                .list_replay_frames(&inst.instance_id)
                .map_err(|err| Box::new(map_store_err(&err)))?
                .len();
            let replay_segment_count = store
                .list_replay_segments(&inst.instance_id)
                .map_err(|err| Box::new(map_store_err(&err)))?
                .len();
            let mut obj = serde_json::to_value(&inst).unwrap_or_else(|_| json!({}));
            if let Some(map) = obj.as_object_mut() {
                map.insert("autosave_count".to_owned(), json!(autosaves.len()));
                map.insert("replay_frame_count".to_owned(), json!(replay_frame_count));
                map.insert(
                    "replay_segment_count".to_owned(),
                    json!(replay_segment_count),
                );
                map.insert(
                    "latest_checkpoint_seq".to_owned(),
                    json!(latest_checkpoint_seq),
                );
            }
            enriched.push(obj);
        }
        Ok(json_nosniff(
            StatusCode::OK,
            json!({ "ok": true, "count": enriched.len(), "instances": enriched }),
        ))
    }) {
        Ok(resp) => resp,
        Err(resp) => *resp,
    }
}

/// `GET /api/instances/{id}`
pub(super) async fn api_instance_get(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    if let Some(resp) = check_id("instance_id", &id) {
        return resp;
    }
    match with_store_read(&state, |store| {
        let inst = match store.get_instance(&id) {
            Ok(Some(rec)) => rec,
            Ok(None) => {
                return Err(Box::new(error_json(
                    StatusCode::NOT_FOUND,
                    "instance_not_found",
                    format!("instance `{id}` not found"),
                )));
            }
            Err(err) => return Err(Box::new(map_store_err(&err))),
        };
        let history = store.policy_history(&id).unwrap_or_default();
        let autosaves = store.list_autosaves(&id).unwrap_or_default();
        let replay_frames = store.list_replay_frames(&id).unwrap_or_default();
        let replay_segments = store.list_replay_segments(&id).unwrap_or_default();
        Ok(json_nosniff(
            StatusCode::OK,
            json!({
                "ok": true,
                "instance": inst,
                "policy_history": history,
                "autosave_count": autosaves.len(),
                "replay_frame_count": replay_frames.len(),
                "replay_segment_count": replay_segments.len(),
            }),
        ))
    }) {
        Ok(resp) => resp,
        Err(resp) => *resp,
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct PolicyUpdateReq {
    policy: String,
    reason: String,
    #[serde(default)]
    allow_demotion: bool,
    keep_latest_checkpoints: Option<u32>,
}

/// `POST /api/instances/{id}/policy`
pub(super) async fn api_instance_policy_post(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<PolicyUpdateReq>,
) -> Response {
    if let Some(resp) = check_id("instance_id", &id) {
        return resp;
    }
    let next_policy = match parse_policy(
        Some(req.policy.as_str()),
        Some(req.reason.as_str()),
        req.keep_latest_checkpoints,
    ) {
        Ok(p) => p,
        Err(msg) => return error_json(StatusCode::BAD_REQUEST, "invalid_policy", msg),
    };
    if let Err(err) = assert_policy_ownership_invariant(&next_policy) {
        return error_json(
            StatusCode::BAD_REQUEST,
            "ownership_invariant",
            err.to_string(),
        );
    }
    let now = unix_now_ms().max(1);

    let (updated, transition) = match with_store_write(&state, |store| {
        store
            .transition_policy(
                &id,
                next_policy,
                req.reason.trim(),
                [0x01_u8; 32],
                req.allow_demotion,
                now,
            )
            .map_err(|err| Box::new(map_store_err(&err)))
    }) {
        Ok(pair) => pair,
        Err(resp) => return *resp,
    };
    if let Some(resp) = persist_namespace(&state).await {
        return resp;
    }
    json_nosniff(
        StatusCode::OK,
        json!({ "ok": true, "instance": updated, "transition": transition }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct AutoSaveReq {
    seq: Option<u64>,
    tick: u64,
    schema_version: Option<u32>,
    write_lease_epoch: u64,
    state: String,
    #[serde(default)]
    milestone: bool,
}

/// `POST /api/instances/{id}/autosave`
pub(super) async fn api_instance_autosave_post(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<AutoSaveReq>,
) -> Response {
    if let Some(resp) = check_id("instance_id", &id) {
        return resp;
    }
    let payload = req.state.as_bytes();
    if payload.is_empty() {
        return error_json(
            StatusCode::BAD_REQUEST,
            "empty_payload",
            "autosave payload must not be empty",
        );
    }
    if payload.len() > MAX_AUTOSAVE_PAYLOAD_BYTES {
        return error_json(
            StatusCode::PAYLOAD_TOO_LARGE,
            "payload_too_large",
            format!("autosave payload exceeds {MAX_AUTOSAVE_PAYLOAD_BYTES} bytes"),
        );
    }
    let now = unix_now_ms().max(1);

    let outcome = match with_store_write(&state, |store| {
        store
            .put_autosave(
                &id,
                req.tick,
                req.schema_version.unwrap_or(1),
                req.write_lease_epoch,
                payload,
                req.milestone,
                now,
                req.seq,
            )
            .map_err(|err| Box::new(map_store_err(&err)))
    }) {
        Ok(out) => out,
        Err(resp) => return *resp,
    };
    if let Some(resp) = persist_namespace(&state).await {
        return resp;
    }
    let cp = &outcome.checkpoint;
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "checkpoint_id": hex_encode(&cp.checkpoint_digest()),
            "state_blake3": hex_encode(&cp.state_blake3),
            "seq": cp.seq,
            "tick": cp.tick,
            "write_lease_epoch": cp.write_lease_epoch,
            "milestone": cp.milestone,
            "retained_count": outcome.retained_count,
            "pruned_count": outcome.pruned_checkpoints.len(),
        }),
    )
}

/// `GET /api/instances/{id}/autosave/latest`
pub(super) async fn api_instance_autosave_latest(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    if let Some(resp) = check_id("instance_id", &id) {
        return resp;
    }
    match with_store_read(&state, |store| match store.latest_autosave(&id) {
        Ok(Some((cp, bytes))) => {
            let state_utf8 = String::from_utf8(bytes.clone()).ok();
            let state_b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
            Ok(json_nosniff(
                StatusCode::OK,
                json!({
                    "ok": true,
                    "checkpoint": cp,
                    "state_blake3": hex_encode(&cp.state_blake3),
                    "state_utf8": state_utf8,
                    "state_base64": state_b64,
                }),
            ))
        }
        Ok(None) => Err(Box::new(error_json(
            StatusCode::NOT_FOUND,
            "autosave_not_found",
            format!("no autosaves found for instance `{id}`"),
        ))),
        Err(err) => Err(Box::new(map_store_err(&err))),
    }) {
        Ok(resp) => resp,
        Err(resp) => *resp,
    }
}

/// `GET /api/instances/{id}/autosaves`
pub(super) async fn api_instance_autosaves_list(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    if let Some(resp) = check_id("instance_id", &id) {
        return resp;
    }
    match with_store_read(&state, |store| {
        store
            .list_autosaves(&id)
            .map_err(|err| Box::new(map_store_err(&err)))
    }) {
        Ok(checkpoints) => json_nosniff(
            StatusCode::OK,
            json!({ "ok": true, "count": checkpoints.len(), "checkpoints": checkpoints }),
        ),
        Err(resp) => *resp,
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct ReplayFrameReq {
    seq: Option<u64>,
    tick: u64,
    actor: String,
    action: Value,
    post_state_blake3: Option<String>,
    keyframe_state: Option<String>,
    initial_state: Option<String>,
    initial_state_blake3: Option<String>,
    #[serde(default)]
    seal_segment: bool,
    initial_seed: Option<u64>,
    keyframe_interval: Option<u32>,
}

fn parse_digest_hex(field: &str, hex_str: &str) -> Result<[u8; 32], Response> {
    let Some(decoded) = hex_decode(hex_str.trim()) else {
        return Err(error_json(
            StatusCode::BAD_REQUEST,
            "invalid_digest",
            format!("{field} must be valid 64-char hex"),
        ));
    };
    <[u8; 32]>::try_from(decoded).map_err(|bytes| {
        error_json(
            StatusCode::BAD_REQUEST,
            "invalid_digest",
            format!(
                "{field} must be 32 bytes (64 hex chars), got {} bytes",
                bytes.len()
            ),
        )
    })
}

/// `POST /api/instances/{id}/replay/frame`
pub(super) async fn api_instance_replay_frame_post(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<ReplayFrameReq>,
) -> Response {
    if let Some(resp) = check_id("instance_id", &id) {
        return resp;
    }
    if let Some(resp) = check_id("actor", &req.actor) {
        return resp;
    }
    if let Some(kf) = &req.keyframe_state
        && kf.len() > MAX_AUTOSAVE_PAYLOAD_BYTES
    {
        return error_json(
            StatusCode::PAYLOAD_TOO_LARGE,
            "payload_too_large",
            "keyframe_state exceeds limit",
        );
    }
    if let Some(init_state) = &req.initial_state
        && init_state.len() > MAX_AUTOSAVE_PAYLOAD_BYTES
    {
        return error_json(
            StatusCode::PAYLOAD_TOO_LARGE,
            "payload_too_large",
            "initial_state exceeds limit",
        );
    }

    let parsed_init_digest = match req.initial_state_blake3.as_deref() {
        Some(hex_str) => match parse_digest_hex("initial_state_blake3", hex_str) {
            Ok(d) => Some(d),
            Err(resp) => return resp,
        },
        None => None,
    };
    if let (Some(init_state), Some(expected)) = (&req.initial_state, parsed_init_digest) {
        let actual = *raw_content_id(init_state.as_bytes()).digest();
        if actual != expected {
            return error_json(
                StatusCode::BAD_REQUEST,
                "initial_state_mismatch",
                "initial_state_blake3 does not match BLAKE3(initial_state)",
            );
        }
    }

    let kf_bytes = req.keyframe_state.as_deref().map(str::as_bytes);
    let post_state_blake3 = match (&req.post_state_blake3, kf_bytes) {
        (Some(hex_str), _) => match parse_digest_hex("post_state_blake3", hex_str) {
            Ok(arr) => arr,
            Err(resp) => return resp,
        },
        (None, Some(bytes)) => *raw_content_id(bytes).digest(),
        (None, None) => {
            return error_json(
                StatusCode::BAD_REQUEST,
                "missing_state_digest",
                "provide post_state_blake3 or keyframe_state",
            );
        }
    };

    let now = unix_now_ms().max(1);
    let action_json = match serde_json::to_string(&req.action) {
        Ok(s) => s,
        Err(err) => {
            return error_json(StatusCode::BAD_REQUEST, "invalid_action", err.to_string());
        }
    };

    let (committed, sealed) = match with_store_write(&state, |store| {
        let inst = match store.get_instance(&id) {
            Ok(Some(rec)) => rec,
            Ok(None) => {
                return Err(Box::new(error_json(
                    StatusCode::NOT_FOUND,
                    "instance_not_found",
                    format!("instance `{id}` not found"),
                )));
            }
            Err(err) => return Err(Box::new(map_store_err(&err))),
        };

        let header_started_ms = match store.get_replay_header(&id) {
            Ok(Some(existing)) => existing.started_at_mono_ms,
            Ok(None) => {
                let (init_blob, initial_state_blake3): (Option<&[u8]>, [u8; 32]) =
                    match (req.initial_state.as_deref(), parsed_init_digest) {
                        (Some(init_str), _) => {
                            let bytes = init_str.as_bytes();
                            (Some(bytes), *raw_content_id(bytes).digest())
                        }
                        (None, Some(expected)) => (None, expected),
                        (None, None) => {
                            let default_init: &[u8] = b"initial-state";
                            (Some(default_init), *raw_content_id(default_init).digest())
                        }
                    };
                let hdr = ReplayHeader {
                    instance_id: id.clone(),
                    app_id: inst.app_id,
                    app_version: "1.0.0".to_owned(),
                    world_id: inst.world_id,
                    initial_seed: req.initial_seed.unwrap_or(1),
                    initial_state_blake3,
                    players: vec![req.actor.clone()],
                    started_at_mono_ms: now,
                    keyframe_interval: req.keyframe_interval.unwrap_or(16).max(1),
                };
                store
                    .init_replay(&hdr, init_blob)
                    .map_err(|err| Box::new(map_store_err(&err)))?;
                hdr.started_at_mono_ms
            }
            Err(err) => return Err(Box::new(map_store_err(&err))),
        };

        let existing_frames = store
            .list_replay_frames(&id)
            .map_err(|err| Box::new(map_store_err(&err)))?;
        let seq = req.seq.unwrap_or(existing_frames.len() as u64);
        let min_ts = existing_frames.last().map_or(header_started_ms, |f| {
            f.recorded_at_mono_ms.max(header_started_ms)
        });
        let frame = ReplayFrame {
            seq,
            tick: req.tick,
            recorded_at_mono_ms: now.max(min_ts),
            actor_id: req.actor,
            action_json,
            post_state_blake3,
            keyframe_blob_id: kf_bytes.map(|_| post_state_blake3),
        };
        let committed = store
            .append_replay_frame(&id, frame, kf_bytes)
            .map_err(|err| Box::new(map_store_err(&err)))?;
        let sealed = if req.seal_segment {
            Some(
                store
                    .seal_replay_segment(&id, None)
                    .map_err(|err| Box::new(map_store_err(&err)))?,
            )
        } else {
            None
        };
        Ok((committed, sealed))
    }) {
        Ok(pair) => pair,
        Err(resp) => return *resp,
    };

    if let Some(resp) = persist_namespace(&state).await {
        return resp;
    }
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "frame_seq": committed.seq,
            "tick": committed.tick,
            "post_state_blake3": hex_encode(&committed.post_state_blake3),
            "has_keyframe": committed.keyframe_blob_id.is_some(),
            "segment": sealed.as_ref().map(|s| json!({
                "segment_seq": s.segment_seq,
                "frame_count": s.frame_count,
                "segment_root": hex_encode(&s.segment_root),
            })),
        }),
    )
}

/// `GET /api/instances/{id}/replay`
pub(super) async fn api_instance_replay_get(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    if let Some(resp) = check_id("instance_id", &id) {
        return resp;
    }
    match with_store_read(&state, |store| {
        let header = match store.get_replay_header(&id) {
            Ok(Some(h)) => h,
            Ok(None) => {
                return Err(Box::new(error_json(
                    StatusCode::NOT_FOUND,
                    "replay_not_initialized",
                    format!("replay not initialized for `{id}`"),
                )));
            }
            Err(err) => return Err(Box::new(map_store_err(&err))),
        };
        let frames = store.list_replay_frames(&id).unwrap_or_default();
        let segments = store.list_replay_segments(&id).unwrap_or_default();
        Ok(json_nosniff(
            StatusCode::OK,
            json!({
                "ok": true,
                "header": header,
                "frame_count": frames.len(),
                "segment_count": segments.len(),
                "frames": frames,
                "segments": segments,
            }),
        ))
    }) {
        Ok(resp) => resp,
        Err(resp) => *resp,
    }
}

/// `GET /api/instances/{id}/replay/verify`
pub(super) async fn api_instance_replay_verify(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    if let Some(resp) = check_id("instance_id", &id) {
        return resp;
    }
    match with_store_read(&state, |store| {
        store
            .verify_replay(&id)
            .map_err(|err| Box::new(map_store_err(&err)))
    }) {
        Ok(report) => json_nosniff(
            StatusCode::OK,
            json!({
                "ok": true,
                "valid": true,
                "header_digest": hex_encode(&report.header_digest),
                "frame_count": report.frame_count,
                "segment_count": report.segment_count,
                "keyframe_count": report.keyframe_count,
                "final_state_blake3": hex_encode(&report.final_state_blake3),
                "head_segment_root": report.head_segment_root.as_ref().map(|r| hex_encode(r)),
            }),
        ),
        Err(resp) => *resp,
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct SeekQuery {
    seq: Option<u64>,
    tick: Option<u64>,
}

/// `GET /api/instances/{id}/replay/seek?seq=N` (or `?tick=T`)
pub(super) async fn api_instance_replay_seek(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<SeekQuery>,
) -> Response {
    if let Some(resp) = check_id("instance_id", &id) {
        return resp;
    }
    match with_store_read(&state, |store| {
        let plan = match (query.seq, query.tick) {
            (Some(seq), _) => store
                .seek_replay_by_seq(&id, seq)
                .map_err(|err| Box::new(map_store_err(&err)))?,
            (None, Some(tick)) => store
                .seek_replay_by_tick(&id, tick)
                .map_err(|err| Box::new(map_store_err(&err)))?,
            (None, None) => {
                return Err(Box::new(error_json(
                    StatusCode::BAD_REQUEST,
                    "missing_seek_target",
                    "specify query parameter `seq` or `tick`",
                )));
            }
        };
        let (kf_utf8, kf_b64) = match plan.base_keyframe_blob_id {
            Some(digest) => match store.get_blob_verified(&digest) {
                Ok(Some(bytes)) => (
                    String::from_utf8(bytes.clone()).ok(),
                    Some(base64::engine::general_purpose::STANDARD.encode(&bytes)),
                ),
                Ok(None) => (None, None),
                Err(err) => return Err(Box::new(map_store_err(&err))),
            },
            None => (None, None),
        };
        Ok(json_nosniff(
            StatusCode::OK,
            json!({
                "ok": true,
                "seek_plan": plan,
                "base_keyframe_utf8": kf_utf8,
                "base_keyframe_base64": kf_b64,
            }),
        ))
    }) {
        Ok(resp) => resp,
        Err(resp) => *resp,
    }
}
