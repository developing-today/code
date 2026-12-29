//! `id host pool`: multi-instance scaling pool management (`status`, `spawn`,
//! `route`, `scale`, `peers`, `drain`) backed by
//! [`id_worlds::instance_pool::InstancePoolOrchestrator`] (`#6285`).

use std::path::Path;
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use ed25519_dalek::VerifyingKey;
use id_worlds::instance_pool::{
    GameInstanceDescriptor, HostingShape, InstancePoolConfig, InstancePoolOrchestrator,
    LanGameRegistration, ParticipantRole, RouteTarget,
};
use id_worlds::world::overload::OverloadLevel;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::cli::host::HostPoolCommand;
use crate::commands::host_lan::parse_persistence_class;

const POOL_STATE_FILE: &str = "host_pool_state.json";

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PersistedPeer {
    identity: String,
    key_hex: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct PersistedPoolState {
    #[serde(default)]
    next_instance_seq: u64,
    overload: OverloadLevel,
    registrations: Vec<LanGameRegistration>,
    instances: Vec<GameInstanceDescriptor>,
    peers: Vec<PersistedPeer>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn now_unix() -> u64 {
    now_ms() / 1_000
}

fn decode_hex_32(raw: &str) -> Result<[u8; 32]> {
    let trimmed = raw.trim();
    if trimmed.len() != 64 {
        bail!("verifying key must be 64 hex characters");
    }
    let mut out = [0u8; 32];
    for (idx, slot) in out.iter_mut().enumerate() {
        let pair = trimmed
            .get(idx * 2..idx * 2 + 2)
            .context("invalid hex slice")?;
        *slot = u8::from_str_radix(pair, 16).context("invalid hex byte in verifying key")?;
    }
    Ok(out)
}

fn parse_overload(raw: &str) -> Result<OverloadLevel> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "healthy" => Ok(OverloadLevel::Healthy),
        "warning" => Ok(OverloadLevel::Warning),
        "critical" => Ok(OverloadLevel::Critical),
        "refusing_new_work" | "refusing-new-work" => Ok(OverloadLevel::RefusingNewWork),
        other => bail!(
            "unknown overload level `{other}`; expected healthy|warning|critical|refusing_new_work"
        ),
    }
}

fn parse_role(raw: &str) -> Result<ParticipantRole> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "player" => Ok(ParticipantRole::Player),
        "spectator" => Ok(ParticipantRole::Spectator),
        other => bail!("unknown participant role `{other}`; expected player|spectator"),
    }
}

fn load_pool_state(root: &Path) -> Result<PersistedPoolState> {
    let path = root.join(POOL_STATE_FILE);
    if !path.exists() {
        return Ok(PersistedPoolState::default());
    }
    let raw =
        std::fs::read(&path).with_context(|| format!("reading pool state {}", path.display()))?;
    serde_json::from_slice(&raw).with_context(|| format!("parsing pool state {}", path.display()))
}

fn save_pool_state(root: &Path, state: &PersistedPoolState) -> Result<()> {
    std::fs::create_dir_all(root)
        .with_context(|| format!("creating pool root {}", root.display()))?;
    let path = root.join(POOL_STATE_FILE);
    let tmp = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(state).context("serializing pool state")?;
    std::fs::write(&tmp, bytes)
        .with_context(|| format!("writing temp pool state {}", tmp.display()))?;
    std::fs::rename(&tmp, &path)
        .with_context(|| format!("replacing pool state {}", path.display()))?;
    Ok(())
}

fn hydrate_orchestrator(
    root: &Path,
    state: &PersistedPoolState,
) -> Result<InstancePoolOrchestrator> {
    let mut pool = InstancePoolOrchestrator::new(
        format!("local-pool:{}", root.display()),
        InstancePoolConfig::default(),
    );
    pool.set_overload_level(state.overload);
    pool.set_next_instance_seq(state.next_instance_seq);
    for reg in &state.registrations {
        pool.register_game(reg.clone());
    }
    for inst in &state.instances {
        pool.restore_instance(inst.clone())
            .map_err(|err| anyhow::anyhow!("{err}"))?;
    }
    for peer in &state.peers {
        let bytes = decode_hex_32(&peer.key_hex)?;
        let vk = VerifyingKey::from_bytes(&bytes)
            .map_err(|err| anyhow::anyhow!("invalid peer key {}: {err}", peer.identity))?;
        pool.configure_spill_peer(peer.identity.clone(), vk);
    }
    Ok(pool)
}

fn persist_from_orchestrator(
    root: &Path,
    state: &mut PersistedPoolState,
    pool: &InstancePoolOrchestrator,
) -> Result<()> {
    state.next_instance_seq = pool.next_instance_seq();
    state.overload = pool.overload_level();
    state.instances = pool.instances().into_iter().cloned().collect();
    save_pool_state(root, state)
}

/// Executes one `id host pool` action and returns its structured JSON payload.
pub fn run_host_pool_action(command: HostPoolCommand) -> Result<Value> {
    let now = now_ms();
    let unix = now_unix();
    match command {
        HostPoolCommand::Status { root, app_id, .. } => {
            let state = load_pool_state(&root)?;
            let filtered: Vec<&GameInstanceDescriptor> = state
                .instances
                .iter()
                .filter(|inst| app_id.as_deref().is_none_or(|f| inst.app_id == f))
                .collect();
            Ok(json!({
                "action": "pool_status",
                "overload": state.overload,
                "instance_count": filtered.len(),
                "peer_count": state.peers.len(),
                "instances": filtered,
            }))
        }
        HostPoolCommand::Spawn {
            root,
            app_id,
            world_id,
            title,
            max_players,
            shape,
            persistence,
            ..
        } => {
            if app_id.trim().is_empty() {
                bail!("app_id must not be empty");
            }
            let hosting_shape = HostingShape::from_str(&shape).map_err(anyhow::Error::msg)?;
            let persistence_class = parse_persistence_class(&persistence, &app_id)?;
            let mut state = load_pool_state(&root)?;
            let mut pool = hydrate_orchestrator(&root, &state)?;
            let reg = LanGameRegistration {
                app_id: app_id.clone(),
                title: title.unwrap_or_else(|| app_id.clone()),
                max_players: max_players.max(1),
                supports_spectators: true,
                default_persistence: persistence_class.clone(),
                requires_cross_world_write: false,
            };
            pool.register_game(reg.clone());
            if !state.registrations.iter().any(|r| r.app_id == reg.app_id) {
                state.registrations.push(reg);
            }
            let inst = pool
                .spawn_local_instance(
                    &app_id,
                    world_id,
                    hosting_shape,
                    Some(persistence_class),
                    now,
                )
                .map_err(|err| anyhow::anyhow!("{err}"))?;
            persist_from_orchestrator(&root, &mut state, &pool)?;
            Ok(json!({
                "action": "pool_spawn",
                "instance": inst,
            }))
        }
        HostPoolCommand::Route {
            root,
            app_id,
            role,
            journal_tip,
            ..
        } => {
            let parsed_role = parse_role(&role)?;
            let mut state = load_pool_state(&root)?;
            let mut pool = hydrate_orchestrator(&root, &state)?;
            let target = pool
                .route_participant(&app_id, parsed_role, journal_tip, unix, now)
                .map_err(|err| anyhow::anyhow!("{err}"))?;
            persist_from_orchestrator(&root, &mut state, &pool)?;
            let target_json = match &target {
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
                } => {
                    json!({ "target": "spilled_peer", "app_id": app_id, "target_host": target_host })
                }
            };
            Ok(json!({
                "action": "pool_route",
                "app_id": app_id,
                "role": role,
                "route": target_json,
            }))
        }
        HostPoolCommand::Scale {
            root,
            app_id,
            journal_tip,
            overload,
            ..
        } => {
            let mut state = load_pool_state(&root)?;
            let mut pool = hydrate_orchestrator(&root, &state)?;
            if let Some(level) = overload {
                pool.set_overload_level(parse_overload(&level)?);
                persist_from_orchestrator(&root, &mut state, &pool)?;
            }
            let decisions = pool.evaluate_scaling(&app_id, journal_tip, unix, now);
            Ok(json!({
                "action": "pool_scale",
                "app_id": app_id,
                "overload": pool.overload_level(),
                "decisions": decisions,
            }))
        }
        HostPoolCommand::Peers {
            root,
            add,
            key_hex,
            journal_tip,
            ..
        } => {
            let mut state = load_pool_state(&root)?;
            if let Some(identity) = add {
                let raw_key = key_hex.context("--key-hex is required with --add")?;
                let bytes = decode_hex_32(&raw_key)?;
                let _ =
                    id_core::graph::journal_batch::validate_ed25519_public_key(&bytes, "peer_key")
                        .map_err(|err| anyhow::anyhow!("invalid peer key: {err}"))?;
                state.peers.retain(|p| p.identity != identity);
                state.peers.push(PersistedPeer {
                    identity,
                    key_hex: raw_key.trim().to_ascii_lowercase(),
                });
                save_pool_state(&root, &state)?;
            }
            let pool = hydrate_orchestrator(&root, &state)?;
            let statuses = pool.spill_peer_status(journal_tip);
            Ok(json!({
                "action": "pool_peers",
                "peers": state.peers.iter().map(|p| {
                    let eligible = statuses.iter().find(|(id, _)| id == &p.identity).is_some_and(|(_, e)| *e);
                    json!({ "identity": p.identity, "key_hex": p.key_hex, "eligible": eligible })
                }).collect::<Vec<_>>(),
            }))
        }
        HostPoolCommand::Drain {
            root,
            instance_id,
            idle_ms,
            ..
        } => {
            let mut state = load_pool_state(&root)?;
            let mut pool = hydrate_orchestrator(&root, &state)?;
            let drained = if let Some(id) = instance_id {
                let hook = pool
                    .drain_instance(&id)
                    .map_err(|err| anyhow::anyhow!("{err}"))?;
                vec![(id, hook)]
            } else {
                let effective_now = now.saturating_add(idle_ms.unwrap_or(0));
                pool.drain_idle(effective_now)
            };
            persist_from_orchestrator(&root, &mut state, &pool)?;
            Ok(json!({
                "action": "pool_drain",
                "drained_count": drained.len(),
                "remaining_count": pool.instances().len(),
                "drained": drained.into_iter().map(|(id, hook)| json!({
                    "instance_id": id,
                    "checkpoint_hook": hook,
                })).collect::<Vec<_>>(),
            }))
        }
    }
}

/// Runs `id host pool ...` and prints human-readable or `--json` output.
pub fn cmd_host_pool(command: HostPoolCommand) -> Result<()> {
    let as_json = matches!(
        command,
        HostPoolCommand::Status { json: true, .. }
            | HostPoolCommand::Spawn { json: true, .. }
            | HostPoolCommand::Route { json: true, .. }
            | HostPoolCommand::Scale { json: true, .. }
            | HostPoolCommand::Peers { json: true, .. }
            | HostPoolCommand::Drain { json: true, .. }
    );
    let payload = run_host_pool_action(command)?;
    if as_json {
        println!("{}", serde_json::to_string_pretty(&payload)?);
    } else {
        println!("{}", serde_json::to_string(&payload)?);
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn host_pool_spawn_route_scale_and_drain_protects_pinned() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();

        let auto = run_host_pool_action(HostPoolCommand::Spawn {
            root: root.clone(),
            app_id: "chess".to_owned(),
            world_id: Some("w-auto".to_owned()),
            title: Some("Chess Auto".to_owned()),
            max_players: 2,
            shape: "community-hub".to_owned(),
            persistence: "autosaved".to_owned(),
            json: true,
        })
        .unwrap();
        let auto_id = auto["instance"]["instance_id"].as_str().unwrap().to_owned();

        let pinned = run_host_pool_action(HostPoolCommand::Spawn {
            root: root.clone(),
            app_id: "chess".to_owned(),
            world_id: Some("w-perm".to_owned()),
            title: Some("Chess Permanent".to_owned()),
            max_players: 2,
            shape: "hosted-backstop".to_owned(),
            persistence: "pinned".to_owned(),
            json: true,
        })
        .unwrap();
        let pinned_id = pinned["instance"]["instance_id"]
            .as_str()
            .unwrap()
            .to_owned();

        // Route one player onto one of the instances.
        let routed = run_host_pool_action(HostPoolCommand::Route {
            root: root.clone(),
            app_id: "chess".to_owned(),
            role: "player".to_owned(),
            journal_tip: 10,
            json: true,
        })
        .unwrap();
        assert_eq!(routed["route"]["target"], "local_instance");

        // Explicit drain of pinned instance fails closed.
        let err = run_host_pool_action(HostPoolCommand::Drain {
            root: root.clone(),
            instance_id: Some(pinned_id),
            idle_ms: None,
            json: true,
        });
        assert!(err.is_err());

        // Explicit drain of autosaved instance succeeds and emits DrainCheckpointHook.
        let drained = run_host_pool_action(HostPoolCommand::Drain {
            root,
            instance_id: Some(auto_id),
            idle_ms: None,
            json: true,
        })
        .unwrap();
        assert_eq!(drained["drained_count"], 1);
        assert!(drained["drained"][0]["checkpoint_hook"].is_object());
        assert_eq!(drained["remaining_count"], 1);
    }

    #[test]
    fn host_pool_preserves_instance_ids_across_drain_and_rehydrate() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();

        let first = run_host_pool_action(HostPoolCommand::Spawn {
            root: root.clone(),
            app_id: "chess".to_owned(),
            world_id: Some("w-1".to_owned()),
            title: None,
            max_players: 2,
            shape: "community-hub".to_owned(),
            persistence: "autosaved".to_owned(),
            json: true,
        })
        .unwrap();
        let second = run_host_pool_action(HostPoolCommand::Spawn {
            root: root.clone(),
            app_id: "chess".to_owned(),
            world_id: Some("w-2".to_owned()),
            title: None,
            max_players: 2,
            shape: "community-hub".to_owned(),
            persistence: "autosaved".to_owned(),
            json: true,
        })
        .unwrap();
        assert_eq!(first["instance"]["instance_id"], "chess-inst-0001");
        assert_eq!(second["instance"]["instance_id"], "chess-inst-0002");

        // Drain chess-inst-0001.
        let drained1 = run_host_pool_action(HostPoolCommand::Drain {
            root: root.clone(),
            instance_id: Some("chess-inst-0001".to_owned()),
            idle_ms: None,
            json: true,
        })
        .unwrap();
        assert_eq!(drained1["drained_count"], 1);
        assert_eq!(drained1["remaining_count"], 1);

        // Status still reports exact ID chess-inst-0002 (NOT renumbered to 0001!).
        let status = run_host_pool_action(HostPoolCommand::Status {
            root: root.clone(),
            app_id: Some("chess".to_owned()),
            json: true,
        })
        .unwrap();
        assert_eq!(status["instance_count"], 1);
        assert_eq!(status["instances"][0]["instance_id"], "chess-inst-0002");

        // Explicitly draining chess-inst-0002 succeeds cleanly!
        let drained2 = run_host_pool_action(HostPoolCommand::Drain {
            root,
            instance_id: Some("chess-inst-0002".to_owned()),
            idle_ms: None,
            json: true,
        })
        .unwrap();
        assert_eq!(drained2["drained_count"], 1);
        assert_eq!(drained2["remaining_count"], 0);
    }
}
