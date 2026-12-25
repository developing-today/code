//! `id host lan`: one-call LAN game hosting, Shape 2 ticket minting/verification,
//! custom encrypted relay validation, and LAN discovery directory (`#23029`).

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use ed25519_dalek::SigningKey;
use id_core::connectivity::{ConnectionPathKind, validate_relay_url};
use id_sync::lan_ticket::{Shape2Ticket, endpoint_ticket_for_addr};
use id_worlds::instance_pool::{
    HostedLanGame, HostingShape, InstancePersistenceClass, InstancePoolConfig,
    LanGameHostController, LanGameRegistration, LanHostRequest,
};
use iroh::{EndpointAddr, TransportAddr};
use iroh_base::SecretKey;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::cli::host::HostLanCommand;

const LAN_STATE_FILE: &str = "host_lan_state.json";
const LAN_KEY_FILE: &str = "lan_host.key";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct PersistedLanState {
    #[serde(default)]
    next_instance_seq: u64,
    hosted: Vec<HostedLanGame>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Parses `--persistence ephemeral|autosaved|pinned` into an
/// [`InstancePersistenceClass`].
pub fn parse_persistence_class(raw: &str, app_id: &str) -> Result<InstancePersistenceClass> {
    match raw.trim().to_ascii_lowercase().as_str() {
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
        other => bail!("unknown persistence class `{other}`; expected ephemeral|autosaved|pinned"),
    }
}

fn load_or_create_lan_key(root: &Path) -> Result<SigningKey> {
    std::fs::create_dir_all(root)
        .with_context(|| format!("creating LAN host root {}", root.display()))?;
    let key_path = root.join(LAN_KEY_FILE);
    if key_path.exists() {
        let bytes = std::fs::read(&key_path)
            .with_context(|| format!("reading LAN host key {}", key_path.display()))?;
        let arr: [u8; 32] = bytes
            .try_into()
            .map_err(|_err| anyhow::anyhow!("corrupt LAN host key at {}", key_path.display()))?;
        return Ok(SigningKey::from_bytes(&arr));
    }
    let secret = SecretKey::generate();
    let bytes = secret.to_bytes();
    let tmp = key_path.with_extension("key.tmp");
    write_secret_key_file(&tmp, &bytes)?;
    std::fs::rename(&tmp, &key_path)
        .with_context(|| format!("persisting LAN host key {}", key_path.display()))?;
    Ok(SigningKey::from_bytes(&bytes))
}

#[cfg(unix)]
fn write_secret_key_file(path: &Path, bytes: &[u8; 32]) -> Result<()> {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt as _;

    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .with_context(|| format!("creating temp LAN host key {}", path.display()))?;
    file.write_all(bytes)
        .with_context(|| format!("writing temp LAN host key {}", path.display()))?;
    Ok(())
}

#[cfg(not(unix))]
fn write_secret_key_file(path: &Path, bytes: &[u8; 32]) -> Result<()> {
    std::fs::write(path, bytes)
        .with_context(|| format!("writing temp LAN host key {}", path.display()))
}

fn load_lan_state(root: &Path) -> Result<PersistedLanState> {
    let path = root.join(LAN_STATE_FILE);
    if !path.exists() {
        return Ok(PersistedLanState::default());
    }
    let raw =
        std::fs::read(&path).with_context(|| format!("reading LAN state {}", path.display()))?;
    serde_json::from_slice(&raw).with_context(|| format!("parsing LAN state {}", path.display()))
}

fn save_lan_state(root: &Path, state: &PersistedLanState) -> Result<()> {
    std::fs::create_dir_all(root)
        .with_context(|| format!("creating LAN host root {}", root.display()))?;
    let path = root.join(LAN_STATE_FILE);
    let tmp = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(state).context("serializing LAN state")?;
    std::fs::write(&tmp, bytes)
        .with_context(|| format!("writing temp LAN state {}", tmp.display()))?;
    std::fs::rename(&tmp, &path)
        .with_context(|| format!("replacing LAN state {}", path.display()))?;
    Ok(())
}

fn build_endpoint_ticket(key: &SigningKey, lan_addrs: &[SocketAddr]) -> String {
    let secret = SecretKey::from_bytes(&key.to_bytes());
    let addrs: Vec<TransportAddr> = if lan_addrs.is_empty() {
        vec![TransportAddr::Ip(SocketAddr::new(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            4433,
        ))]
    } else {
        lan_addrs.iter().copied().map(TransportAddr::Ip).collect()
    };
    let endpoint_addr = EndpointAddr::from_parts(secret.public(), addrs);
    endpoint_ticket_for_addr(endpoint_addr)
}

/// Executes one `id host lan` action and returns its structured JSON payload.
pub fn run_host_lan_action(command: HostLanCommand) -> Result<Value> {
    let now = now_ms();
    match command {
        HostLanCommand::Start {
            root,
            app_id,
            world_id,
            title,
            max_players,
            relay_urls,
            lan_addrs,
            shape,
            persistence,
            ttl_secs,
            ..
        } => {
            if app_id.trim().is_empty() {
                bail!("app_id must not be empty");
            }
            if ttl_secs == 0 {
                bail!("--ttl-secs must be greater than zero");
            }
            for relay in &relay_urls {
                let _ = validate_relay_url(relay)
                    .with_context(|| format!("invalid --relay-url `{relay}`"))?;
            }
            let parsed_addrs: Vec<SocketAddr> = lan_addrs
                .iter()
                .map(|raw| {
                    SocketAddr::from_str(raw.trim())
                        .with_context(|| format!("invalid --lan-addr `{raw}`"))
                })
                .collect::<Result<Vec<_>>>()?;
            let hosting_shape = HostingShape::from_str(&shape).map_err(anyhow::Error::msg)?;
            let persistence_class = parse_persistence_class(&persistence, &app_id)?;
            let key = load_or_create_lan_key(&root)?;
            let mut state = load_lan_state(&root)?;

            let mut controller = LanGameHostController::new(
                format!("lan-host:{}", root.display()),
                InstancePoolConfig::default(),
            );
            controller.set_next_instance_seq(state.next_instance_seq);
            for existing in &state.hosted {
                controller
                    .restore_hosted_game(existing.clone())
                    .map_err(|err| anyhow::anyhow!("{err}"))?;
            }
            let chosen_title = title.unwrap_or_else(|| app_id.clone());
            let chosen_world_id = world_id
                .unwrap_or_else(|| format!("world-{app_id}-lan-{}", state.hosted.len() + 1));
            let endpoint_ticket = build_endpoint_ticket(&key, &parsed_addrs);
            let initial_path = if !parsed_addrs.is_empty() {
                ConnectionPathKind::LanDirect
            } else if !relay_urls.is_empty() {
                ConnectionPathKind::EncryptedRelay
            } else {
                ConnectionPathKind::LanDirect
            };
            let mut capabilities = BTreeSet::new();
            capabilities.insert("world.read".to_owned());
            capabilities.insert("world.write".to_owned());

            let hosted = controller
                .host_game_on_lan(
                    LanHostRequest {
                        registration: LanGameRegistration {
                            app_id: app_id.clone(),
                            title: chosen_title,
                            max_players: max_players.max(1),
                            supports_spectators: true,
                            default_persistence: persistence_class.clone(),
                            requires_cross_world_write: false,
                        },
                        world_id: chosen_world_id,
                        journal_schema: "id.journal/v1".to_owned(),
                        capabilities,
                        endpoint_ticket,
                        home_relay_urls: relay_urls,
                        lan_addrs: parsed_addrs,
                        facts_hash: *blake3::hash(app_id.as_bytes()).as_bytes(),
                        hosting_shape,
                        persistence: Some(persistence_class),
                        ttl_ms: ttl_secs.saturating_mul(1_000),
                        initial_path,
                    },
                    &key,
                    now,
                )
                .map_err(|err| anyhow::anyhow!("{err}"))?;

            state.next_instance_seq = controller.pool().next_instance_seq();
            state.hosted.push(hosted.clone());
            save_lan_state(&root, &state)?;

            Ok(json!({
                "action": "lan_start",
                "instance_id": hosted.instance.instance_id,
                "world_id": hosted.instance.world_id,
                "app_id": hosted.instance.app_id,
                "hosting_shape": hosted.instance.hosting_shape.as_str(),
                "persistence": hosted.instance.persistence.kind_str(),
                "ticket_uri": hosted.ticket_uri,
                "path": hosted.telemetry.current_path.map(ConnectionPathKind::as_str),
                "e2e_encrypted": hosted.telemetry.e2e_encrypted,
            }))
        }
        HostLanCommand::Discover { root, app_id, .. } => {
            let state = load_lan_state(&root)?;
            let mut entries = Vec::new();
            for item in &state.hosted {
                if let Some(filter) = &app_id
                    && item.instance.app_id != *filter
                {
                    continue;
                }
                let verified = item.ticket.verify(Some(now)).is_ok();
                if verified {
                    entries.push(json!({
                        "instance_id": item.instance.instance_id,
                        "world_id": item.instance.world_id,
                        "app_id": item.instance.app_id,
                        "title": item.instance.title,
                        "hosting_shape": item.instance.hosting_shape.as_str(),
                        "persistence": item.instance.persistence.kind_str(),
                        "occupancy": item.instance.active_players,
                        "max_players": item.instance.max_players,
                        "path": item.telemetry.current_path.map(ConnectionPathKind::as_str),
                        "ticket_uri": item.ticket_uri,
                    }));
                }
            }
            Ok(json!({
                "action": "lan_discover",
                "count": entries.len(),
                "games": entries,
            }))
        }
        HostLanCommand::Ticket {
            root,
            instance_id,
            verify,
            ..
        } => {
            let state = load_lan_state(&root)?;
            let hosted = state
                .hosted
                .iter()
                .find(|item| item.instance.instance_id == instance_id)
                .with_context(|| format!("hosted LAN instance `{instance_id}` not found"))?;
            if verify {
                let decoded = Shape2Ticket::from_uri(&hosted.ticket_uri, Some(now))
                    .map_err(|err| anyhow::anyhow!("ticket verification failed: {err}"))?;
                if decoded.instance_id != instance_id {
                    bail!("ticket instance_id mismatch");
                }
            }
            Ok(json!({
                "action": "lan_ticket",
                "instance_id": hosted.instance.instance_id,
                "world_id": hosted.instance.world_id,
                "verified": verify,
                "ticket_uri": hosted.ticket_uri,
                "relay_urls": hosted.ticket.home_relay_urls,
            }))
        }
        HostLanCommand::Status { root, .. } => {
            let state = load_lan_state(&root)?;
            let live_count = state
                .hosted
                .iter()
                .filter(|item| item.ticket.verify(Some(now)).is_ok())
                .count();
            Ok(json!({
                "action": "lan_status",
                "root": PathBuf::from(&root).display().to_string(),
                "total_hosted": state.hosted.len(),
                "active_tickets": live_count,
                "instances": state.hosted.iter().map(|item| json!({
                    "instance_id": item.instance.instance_id,
                    "world_id": item.instance.world_id,
                    "app_id": item.instance.app_id,
                    "hosting_shape": item.instance.hosting_shape.as_str(),
                    "persistence": item.instance.persistence.kind_str(),
                    "direct_upgrades": item.telemetry.direct_upgrade_count,
                    "relay_fallbacks": item.telemetry.relay_fallback_count,
                    "e2e_encrypted": item.telemetry.e2e_encrypted,
                })).collect::<Vec<_>>(),
            }))
        }
    }
}

/// Runs `id host lan ...` and prints human-readable or `--json` output.
pub fn cmd_host_lan(command: HostLanCommand) -> Result<()> {
    let as_json = matches!(
        command,
        HostLanCommand::Start { json: true, .. }
            | HostLanCommand::Discover { json: true, .. }
            | HostLanCommand::Ticket { json: true, .. }
            | HostLanCommand::Status { json: true, .. }
    );
    let payload = run_host_lan_action(command)?;
    if as_json {
        println!("{}", serde_json::to_string_pretty(&payload)?);
    } else if let Some(uri) = payload.get("ticket_uri").and_then(Value::as_str) {
        println!(
            "lan instance={} world={} ticket={}",
            payload["instance_id"].as_str().unwrap_or("-"),
            payload["world_id"].as_str().unwrap_or("-"),
            uri
        );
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
    fn host_lan_start_discover_ticket_status_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();

        let started = run_host_lan_action(HostLanCommand::Start {
            root: root.clone(),
            app_id: "chess".to_owned(),
            world_id: Some("world-lan-chess".to_owned()),
            title: Some("Friday LAN Chess".to_owned()),
            max_players: 2,
            relay_urls: vec!["https://relay.lan.example:3340".to_owned()],
            lan_addrs: vec!["192.168.1.44:4433".to_owned()],
            shape: "friend-ticket".to_owned(),
            persistence: "pinned".to_owned(),
            ttl_secs: 600,
            json: true,
        })
        .unwrap();
        let inst_id = started["instance_id"].as_str().unwrap().to_owned();
        assert_eq!(started["world_id"], "world-lan-chess");
        assert_eq!(started["hosting_shape"], "friend_ticket");
        assert_eq!(started["persistence"], "pinned_permanent");
        assert!(
            started["ticket_uri"]
                .as_str()
                .unwrap()
                .starts_with("id-ticket://v2/")
        );

        let discovered = run_host_lan_action(HostLanCommand::Discover {
            root: root.clone(),
            app_id: Some("chess".to_owned()),
            json: true,
        })
        .unwrap();
        assert_eq!(discovered["count"], 1);

        let ticket = run_host_lan_action(HostLanCommand::Ticket {
            root: root.clone(),
            instance_id: inst_id,
            verify: true,
            json: true,
        })
        .unwrap();
        assert_eq!(ticket["verified"], true);

        let status = run_host_lan_action(HostLanCommand::Status { root, json: true }).unwrap();
        assert_eq!(status["active_tickets"], 1);
    }

    #[test]
    fn host_lan_start_fails_closed_on_insecure_relay_url() {
        let dir = tempfile::tempdir().unwrap();
        let err = run_host_lan_action(HostLanCommand::Start {
            root: dir.path().to_path_buf(),
            app_id: "chess".to_owned(),
            world_id: None,
            title: None,
            max_players: 2,
            relay_urls: vec!["http://evil.remote.example:3340".to_owned()],
            lan_addrs: Vec::new(),
            shape: "solo-lan".to_owned(),
            persistence: "ephemeral".to_owned(),
            ttl_secs: 60,
            json: true,
        });
        assert!(err.is_err());
    }

    #[test]
    fn host_lan_assigns_unique_instance_ids_enforces_key_perms_and_rejects_tampered_ticket() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();

        let g1 = run_host_lan_action(HostLanCommand::Start {
            root: root.clone(),
            app_id: "chess".to_owned(),
            world_id: Some("w-chess-1".to_owned()),
            title: Some("Chess 1".to_owned()),
            max_players: 2,
            relay_urls: vec!["https://relay.lan.example:3340".to_owned()],
            lan_addrs: vec!["192.168.1.44:4433".to_owned()],
            shape: "solo-lan".to_owned(),
            persistence: "autosaved".to_owned(),
            ttl_secs: 600,
            json: true,
        })
        .unwrap();
        let g2 = run_host_lan_action(HostLanCommand::Start {
            root: root.clone(),
            app_id: "chess".to_owned(),
            world_id: Some("w-chess-2".to_owned()),
            title: Some("Chess 2".to_owned()),
            max_players: 2,
            relay_urls: vec!["https://relay.lan.example:3340".to_owned()],
            lan_addrs: vec!["192.168.1.44:4433".to_owned()],
            shape: "solo-lan".to_owned(),
            persistence: "autosaved".to_owned(),
            ttl_secs: 600,
            json: true,
        })
        .unwrap();
        assert_eq!(g1["instance_id"], "chess-inst-0001");
        assert_eq!(g2["instance_id"], "chess-inst-0002");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(root.join(LAN_KEY_FILE))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }

        // Both tickets are independently retrievable and verifiable.
        let t1 = run_host_lan_action(HostLanCommand::Ticket {
            root: root.clone(),
            instance_id: "chess-inst-0001".to_owned(),
            verify: true,
            json: true,
        })
        .unwrap();
        let t2 = run_host_lan_action(HostLanCommand::Ticket {
            root: root.clone(),
            instance_id: "chess-inst-0002".to_owned(),
            verify: true,
            json: true,
        })
        .unwrap();
        assert_eq!(t1["world_id"], "w-chess-1");
        assert_eq!(t2["world_id"], "w-chess-2");

        // Tamper with persisted ticket_uri for chess-inst-0002 -> verify: true MUST fail closed!
        let mut state = load_lan_state(&root).unwrap();
        let mut tampered_ticket = state.hosted[1].ticket.clone();
        tampered_ticket.signature[0] ^= 0xff;
        let bad_raw = postcard::to_allocvec(&tampered_ticket).unwrap();
        let encoded =
            base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, bad_raw);
        state.hosted[1].ticket_uri = format!("id-ticket://v2/{encoded}");
        save_lan_state(&root, &state).unwrap();

        let err = run_host_lan_action(HostLanCommand::Ticket {
            root,
            instance_id: "chess-inst-0002".to_owned(),
            verify: true,
            json: true,
        });
        assert!(
            err.is_err(),
            "tampered persisted ticket_uri must fail verification"
        );
    }
}
