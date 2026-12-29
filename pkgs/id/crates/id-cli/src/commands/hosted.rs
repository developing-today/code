//! `id hosted`: push to and pull from a hosted ID instance over the
//! signed-object bridge (#15486).
//!
//! The protocol is the library's ([`id_sync::bridge_http`]): every leg
//! carries a fresh ID-key proof, `push` sends each author's events from
//! the hosted next sequence on, and `pull` reads past the local heads
//! until the hosted store reports nothing more. This module loads the
//! key, opens the local event store, and prints.
//!
//! # Output
//!
//! `heads` prints `head author=<HEX> next_seq=<N> head=<ID|->` per
//! author. `push` and `pull` print one line, `<push|pull> events=<N>
//! calls=<N> accepted=<N> duplicate=<N> waiting=<N> forks=<N>
//! refused=<N>`, then `refused <reason>: <message>` per refusal. `pull`
//! then prints `pull-path log committed=<N>` when it resumed from its
//! consumer group's log offset (#29679), or `pull-path per-author
//! reason=<WHY>` when it fell back to per-author positions. `--json`
//! prints one object instead. Any refusal makes the command fail after
//! printing, so a script never mistakes a partial transfer for a
//! complete one.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use ed25519_dalek::SigningKey;
use serde_json::json;

use crate::cli::{HostedCommand, HostedTarget};
use crate::commands::writer_set::open_store;
use crate::{KEY_FILE, load_or_create_keypair};
use id_events::local_events::DIR_NAME;
use id_sync::admission::BridgeBatchAdmission;
use id_sync::bridge::BridgeLimits;
use id_sync::bridge::Head;
use id_sync::bridge_export::{PagedExport, export_page_limit, export_paged};
use id_sync::bridge_http::{
    BridgeHttpClient, DEFAULT_MAX_RESPONSE_BYTES, DEFAULT_REQUEST_TIMEOUT, HostedPullPath,
    LogFallback, ReqwestHttp, TransferReport, pull_all, pull_hosted, push_all,
};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use id_sync::hosted_graph_sync::{HostedGraphSyncCoordinator, SyncDirection};

/// Loads the ID key the binding names. A missing key file is an error,
/// never a fresh key: a new key could not prove the binding.
async fn load_id_key(path: &Path) -> Result<SigningKey> {
    if !path.exists() {
        bail!(
            "no ID key at {}: your hosted binding names this node's key, so run from the node's \
             directory or pass --key-file",
            path.display()
        );
    }
    let path_text = path
        .to_str()
        .with_context(|| format!("the key file path {} is not UTF-8", path.display()))?;
    let secret = load_or_create_keypair(path_text).await?;
    Ok(SigningKey::from_bytes(&secret.to_bytes()))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn heads_json(heads: &[Head]) -> serde_json::Value {
    json!(
        heads
            .iter()
            .map(|head| json!({ "author": head.author, "next_seq": head.next_seq, "head": head.head }))
            .collect::<Vec<_>>()
    )
}

/// The largest blob `id hosted export` reads: above the hosted
/// worker's largest request body, so every stored blob fits.
const MAX_EXPORT_BLOB_BYTES: usize = 128 * 1024 * 1024;

/// Writes a paged export under `out`: `objects.json` (the objects in
/// the `ExportObject` wire shape, sorted by hash) and one file per
/// cited blob under `blobs/`, named by its SHA-256.
fn write_export(out: &Path, export: &PagedExport) -> Result<()> {
    let objects_path = out.join("objects.json");
    if objects_path.exists() {
        bail!("{} already holds an export", out.display());
    }
    let blobs_dir = out.join("blobs");
    std::fs::create_dir_all(&blobs_dir)
        .with_context(|| format!("create {}", blobs_dir.display()))?;
    for blob in &export.blobs {
        let path = blobs_dir.join(&blob.hash);
        std::fs::write(&path, &blob.bytes).with_context(|| format!("write {}", path.display()))?;
    }
    let objects = serde_json::to_vec(&export.objects).context("serialize the exported objects")?;
    std::fs::write(&objects_path, objects)
        .with_context(|| format!("write {}", objects_path.display()))?;
    Ok(())
}

fn print_heads(heads: &[Head], json: bool) {
    if json {
        println!("{}", heads_json(heads));
        return;
    }
    for head in heads {
        println!(
            "head author={} next_seq={} head={}",
            head.author,
            head.next_seq,
            head.head.as_deref().unwrap_or("-")
        );
    }
}

/// Prints a transfer, then fails if the hosted store or the local store
/// refused anything.
fn finish_transfer(action: &str, report: &TransferReport, json: bool) -> Result<()> {
    if json {
        println!(
            "{}",
            json!({
                "action": action,
                "events": report.events,
                "calls": report.calls,
                "accepted": report.accepted,
                "duplicate": report.duplicate,
                "waiting": report.waiting,
                "forks": report.forks,
                "refused": report.refused,
                "heads": heads_json(&report.heads),
            })
        );
    } else {
        println!(
            "{action} events={} calls={} accepted={} duplicate={} waiting={} forks={} refused={}",
            report.events,
            report.calls,
            report.accepted,
            report.duplicate,
            report.waiting,
            report.forks,
            report.refused.len()
        );
        for refusal in &report.refused {
            println!("refused {refusal}");
        }
    }
    if !report.refused.is_empty() {
        bail!("{action}: {} event(s) were refused", report.refused.len());
    }
    Ok(())
}

/// Which path a pull took, for its output line.
enum PullPath {
    /// The consumer group's log offset, and the commit it reached.
    Log(u64),
    /// Per-author positions, and why.
    PerAuthor(&'static str),
}

/// The ID key's first 16 hex characters: a stable, non-secret name
/// for this node's consumer group and lease member.
fn node_name(key: &SigningKey) -> String {
    let public = key.verifying_key().to_bytes();
    public[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// `finish_transfer` for a pull, naming the path it took.
fn finish_pull(report: &TransferReport, path: &PullPath, json: bool) -> Result<()> {
    if json {
        let (name, committed, reason) = match path {
            PullPath::Log(committed) => ("log", Some(*committed), None),
            PullPath::PerAuthor(reason) => ("per_author", None, Some(*reason)),
        };
        println!(
            "{}",
            json!({
                "action": "pull",
                "path": name,
                "log_committed": committed,
                "fallback": reason,
                "events": report.events,
                "calls": report.calls,
                "accepted": report.accepted,
                "duplicate": report.duplicate,
                "waiting": report.waiting,
                "forks": report.forks,
                "refused": report.refused,
                "heads": heads_json(&report.heads),
            })
        );
        if !report.refused.is_empty() {
            bail!("pull: {} event(s) were refused", report.refused.len());
        }
        return Ok(());
    }
    finish_transfer("pull", report, false)?;
    match path {
        PullPath::Log(committed) => println!("pull-path log committed={committed}"),
        PullPath::PerAuthor(reason) => println!("pull-path per-author reason={reason}"),
    }
    Ok(())
}

const CUSTODY_STATE_FILE: &str = "hosted_custody_state.json";

fn custody_state_path(event_store: Option<&Path>) -> PathBuf {
    event_store
        .map_or_else(|| PathBuf::from(DIR_NAME), Path::to_path_buf)
        .join(CUSTODY_STATE_FILE)
}

fn load_or_init_coordinator(
    event_store: Option<&Path>,
    binding: &str,
    url: &str,
) -> HostedGraphSyncCoordinator {
    let path = custody_state_path(event_store);
    if let Ok(bytes) = std::fs::read(&path)
        && let Ok(coord) = serde_json::from_slice::<HostedGraphSyncCoordinator>(&bytes)
        && coord.binding_id() == binding
        && coord.hosted_url() == url
    {
        return coord;
    }
    HostedGraphSyncCoordinator::new(binding, url)
}

fn save_coordinator(event_store: Option<&Path>, coord: &HostedGraphSyncCoordinator) -> Result<()> {
    let path = custody_state_path(event_store);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating custody dir {}", parent.display()))?;
    }
    let tmp = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(coord).context("serializing hosted custody state")?;
    std::fs::write(&tmp, bytes)
        .with_context(|| format!("writing temp custody state {}", tmp.display()))?;
    std::fs::rename(&tmp, &path)
        .with_context(|| format!("saving custody state {}", path.display()))?;
    Ok(())
}

/// Formats verbatim custody state output (`saved`, `pending`, `accepted`,
/// `retained-until`) for `id hosted custody`.
pub fn format_custody_report(coord: &HostedGraphSyncCoordinator) -> serde_json::Value {
    let summary = coord.summary();
    json!({
        "action": "custody",
        "binding": coord.binding_id(),
        "hosted_url": coord.hosted_url(),
        "last_sync_at_ms": coord.last_sync_at_ms(),
        "summary": {
            "saved": summary.saved,
            "pending": summary.pending,
            "accepted": summary.accepted,
            "retained-until": summary.retained_until,
            "refused": summary.refused,
            "outbox_len": summary.outbox_len,
        },
        "records": coord.all_custody(),
    })
}

/// Runs one `id hosted` action against `event_store` (or the default
/// events directory).
pub async fn cmd_hosted(
    event_store: Option<PathBuf>,
    json: bool,
    command: HostedCommand,
) -> Result<()> {
    let HostedTarget {
        url,
        binding,
        key_file,
    } = command.target().clone();
    match command {
        HostedCommand::Custody { .. } => {
            let coord = load_or_init_coordinator(event_store.as_deref(), &binding, &url);
            let report = format_custody_report(&coord);
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                let s = coord.summary();
                println!(
                    "custody binding={binding} saved={} pending={} accepted={} retained-until={} refused={}",
                    s.saved, s.pending, s.accepted, s.retained_until, s.refused
                );
                for rec in coord.all_custody() {
                    println!(
                        "item id={} state={} peer={}",
                        rec.item_id,
                        rec.wire_state(),
                        rec.peer_or_host.as_deref().unwrap_or("-")
                    );
                }
            }
            Ok(())
        }
        other => {
            let key_path = key_file.unwrap_or_else(|| PathBuf::from(KEY_FILE));
            let key = load_id_key(&key_path).await?;
            let node = node_name(&key);
            let client = BridgeHttpClient::new(binding.clone(), key, url.clone());
            let mut http = ReqwestHttp::new()?;
            match other {
                HostedCommand::Export { out, .. } => {
                    let mut blob_http =
                        ReqwestHttp::with_bounds(DEFAULT_REQUEST_TIMEOUT, MAX_EXPORT_BLOB_BYTES)?;
                    let limit =
                        export_page_limit(&BridgeLimits::default(), DEFAULT_MAX_RESPONSE_BYTES);
                    let export = export_paged(&client, &mut http, &mut blob_http, limit)
                        .await
                        .with_context(|| format!("export binding {binding} at {url}"))?;
                    write_export(&out, &export)?;
                    if json {
                        println!(
                            "{}",
                            json!({
                                "objects": export.objects.len(),
                                "blobs": export.blobs.len(),
                                "watermark": export.watermark,
                                "pages": export.pages,
                                "restarts": export.restarts,
                                "out": out.display().to_string(),
                            })
                        );
                    } else {
                        println!(
                            "export objects={} blobs={} watermark={} pages={} out={}",
                            export.objects.len(),
                            export.blobs.len(),
                            export.watermark,
                            export.pages,
                            out.display()
                        );
                    }
                    Ok(())
                }
                HostedCommand::Heads { .. } => {
                    let heads = client
                        .heads(&mut http)
                        .await
                        .with_context(|| format!("read the heads of binding {binding} at {url}"))?;
                    print_heads(&heads, json);
                    Ok(())
                }
                HostedCommand::Push { .. } => {
                    let store = open_store(event_store)?;
                    let report = push_all(&client, &mut http, &store)
                        .await
                        .with_context(|| format!("push to binding {binding} at {url}"))?;
                    finish_transfer("push", &report, json)
                }
                HostedCommand::Pull {
                    log_group,
                    per_author,
                    ..
                } => {
                    let admission_dir = event_store
                        .clone()
                        .unwrap_or_else(|| PathBuf::from(DIR_NAME));
                    let admission = Arc::new(BridgeBatchAdmission::durable(
                        admission_dir,
                        binding.clone(),
                        Arc::new(Mutex::new(RevocationRegistry::new())),
                    ));
                    let client = client.with_admission(admission);
                    let mut store = open_store(event_store)?;
                    if per_author {
                        let report = pull_all(&client, &mut http, &mut store, now_ms())
                            .await
                            .with_context(|| format!("pull from binding {binding} at {url}"))?;
                        return finish_pull(&report, &PullPath::PerAuthor("requested"), json);
                    }
                    let group = log_group.unwrap_or_else(|| format!("peer:{node}"));
                    let member = format!("node-{node}");
                    let pulled =
                        pull_hosted(&client, &mut http, &mut store, &group, &member, now_ms())
                            .await
                            .with_context(|| format!("pull from binding {binding} at {url}"))?;
                    let path = match &pulled.path {
                        HostedPullPath::Log { committed } => PullPath::Log(*committed),
                        HostedPullPath::PerAuthor { reason, .. } => {
                            PullPath::PerAuthor(match reason {
                                LogFallback::UnknownGroup => "new_group",
                                LogFallback::NotReady => "log_not_ready",
                                LogFallback::Busy { .. } => "group_busy",
                                LogFallback::NoLogRoutes => "no_log_routes",
                            })
                        }
                    };
                    finish_pull(&pulled.report, &path, json)
                }
                HostedCommand::Sync { direction, .. } => {
                    let sync_direction = parse_sync_direction(&direction)?;
                    let admission_dir = event_store
                        .clone()
                        .unwrap_or_else(|| PathBuf::from(DIR_NAME));
                    let admission = Arc::new(BridgeBatchAdmission::durable(
                        admission_dir,
                        binding.clone(),
                        Arc::new(Mutex::new(RevocationRegistry::new())),
                    ));
                    let client = client.with_admission(admission);
                    let mut store = open_store(event_store.clone())?;
                    let mut coord =
                        load_or_init_coordinator(event_store.as_deref(), &binding, &url);
                    let outcome = coord
                        .sync_store_with_bridge(
                            &client,
                            &mut http,
                            &mut store,
                            sync_direction,
                            now_ms(),
                        )
                        .await
                        .with_context(|| format!("sync with binding {binding} at {url}"))?;
                    save_coordinator(event_store.as_deref(), &coord)?;
                    if json {
                        println!("{}", serde_json::to_string_pretty(&outcome)?);
                    } else {
                        println!(
                            "sync pushed={} pulled={} accepted={} duplicate={} refused={} pending={}",
                            outcome.pushed_events,
                            outcome.pulled_events,
                            outcome.accepted,
                            outcome.duplicate,
                            outcome.refused.len(),
                            outcome.pending_remaining
                        );
                    }
                    if !outcome.refused.is_empty() {
                        bail!("sync: {} event(s) were refused", outcome.refused.len());
                    }
                    Ok(())
                }
                HostedCommand::Custody { .. } => Ok(()),
            }
        }
    }
}

fn parse_sync_direction(raw: &str) -> Result<SyncDirection> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "push" => Ok(SyncDirection::Push),
        "pull" => Ok(SyncDirection::Pull),
        "both" => Ok(SyncDirection::Both),
        invalid => bail!("invalid --direction `{invalid}`; expected push|pull|both"),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn hosted_custody_report_surfaces_verbatim_states_and_persists() {
        let dir = tempfile::tempdir().unwrap();
        let binding = "0123456789abcdef0123456789abcdef";
        let url = "https://hosted.example";

        let mut coord = HostedGraphSyncCoordinator::new(binding, url);
        let _ = coord.record_local_commit("ev-1", b"one".to_vec(), 1_000);
        let _ = coord.commit_and_queue("ev-2", b"two".to_vec(), 1_100);
        let _ = coord.commit_and_queue("ev-3", b"three".to_vec(), 1_200);
        let _ = coord.record_p2p_frontier_ack("ev-3", "peer-a", 1, 1_300);
        let _ = coord.commit_and_queue("ev-4", b"four".to_vec(), 1_400);
        let _ = coord.record_p2p_frontier_ack("ev-4", "peer-a", 2, 1_450);
        let _ = coord.record_retention_commitment("ev-4", "hosted.example", 9_999_000, 1_500);

        save_coordinator(Some(dir.path()), &coord).unwrap();
        let reloaded = load_or_init_coordinator(Some(dir.path()), binding, url);
        let report = format_custody_report(&reloaded);
        assert_eq!(report["summary"]["saved"], 1);
        assert_eq!(report["summary"]["pending"], 1);
        assert_eq!(report["summary"]["accepted"], 1);
        assert_eq!(report["summary"]["retained-until"], 1);
        assert_eq!(report["summary"]["refused"], 0);

        // Verify --direction maps faithfully to Push, Pull, and Both.
        assert_eq!(parse_sync_direction("push").unwrap(), SyncDirection::Push);
        assert_eq!(parse_sync_direction("pull").unwrap(), SyncDirection::Pull);
        assert_eq!(parse_sync_direction("both").unwrap(), SyncDirection::Both);
        assert!(parse_sync_direction("sideways").is_err());
    }
}
