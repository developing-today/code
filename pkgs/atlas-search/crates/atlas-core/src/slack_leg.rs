//! Atlas E7: the Slack chat-logs leg (#18765, design #9097 §3/§8).
//!
//! A Slack workspace export is a directory per channel holding daily
//! `<YYYY-MM-DD>.json` files, each a JSON array of message objects
//! keyed by `ts`. This leg stages those messages through the #6019
//! `chat-logs` class:
//!
//! - The allowlist ships EMPTY ([`empty_allowlist`]). A channel is
//!   read only after a human adds it; the channel directory name is
//!   checked before any file under it is opened, so off-allowlist
//!   channels are never read at all.
//! - The cursor is per channel: the greatest `ts` read so far. A run
//!   reads only messages after its stored cursor and advances the
//!   cursor only after the run completes with its manifest durable
//!   in sweep state (#6019 §6) — a paused, aborted, guardrail-stopped
//!   or overlap-skipped run advances nothing, so its range is
//!   re-offered whole. Re-running a consumed range stages nothing new.
//! - Bot and heartbeat posts are excluded through the existing
//!   `bot_or_heartbeat` fact, so the closed #6019 reason-code set in
//!   [`crate::sweep::filter_candidate`] decides every outcome; this
//!   module adds no reason codes and enables no schedule (#7969).

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::shards::Tier;
use crate::sweep::{
    CandidateFacts, FilterOutcome, Measurements, RunOutcome, RunRequest, RunStatus, SourceClass,
    filter_candidate, load_state, run_once,
};
use crate::sweep_adapters::DiscoveredItem;

/// The shipped allowlist: empty. Each channel addition is a human
/// approval recorded outside this code; the leg reads nothing until
/// at least one channel is allowlisted by the operator.
#[must_use]
pub fn empty_allowlist() -> HashSet<String> {
    HashSet::new()
}

/// Per-channel cursors: channel name -> greatest Slack `ts` read.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct SlackCursors {
    pub channels: BTreeMap<String, String>,
}

fn cursor_path(state_dir: &Path) -> PathBuf {
    state_dir.join("slack-cursors.json")
}

/// Load the stored cursors (an absent file is a fresh leg).
pub fn load_cursors(state_dir: &Path) -> Result<SlackCursors> {
    let path = cursor_path(state_dir);
    if !path.exists() {
        return Ok(SlackCursors::default());
    }
    let text = std::fs::read_to_string(&path)
        .map_err(|e| Error::backend(format!("slack leg: read {}: {e}", path.display())))?;
    serde_json::from_str(&text)
        .map_err(|e| Error::backend(format!("slack leg: parse {}: {e}", path.display())))
}

fn save_cursors(state_dir: &Path, cursors: &SlackCursors) -> Result<()> {
    std::fs::create_dir_all(state_dir)
        .map_err(|e| Error::backend(format!("slack leg: create {}: {e}", state_dir.display())))?;
    let path = cursor_path(state_dir);
    let tmp = state_dir.join("slack-cursors.json.tmp");
    let text = serde_json::to_string_pretty(cursors)
        .map_err(|e| Error::backend(format!("slack leg: serialize cursors: {e}")))?;
    std::fs::write(&tmp, text)
        .map_err(|e| Error::backend(format!("slack leg: write {}: {e}", tmp.display())))?;
    std::fs::rename(&tmp, &path)
        .map_err(|e| Error::backend(format!("slack leg: rename to {}: {e}", path.display())))
}

/// Compare two Slack `ts` strings (`<seconds>.<fraction>`). The
/// fraction is a fixed-width decimal in real exports, but compare it
/// zero-padded so unpadded fixtures order the same way.
fn ts_after(ts: &str, cursor: &str) -> bool {
    let split = |s: &str| {
        let (secs, frac) = s.split_once('.').unwrap_or((s, ""));
        (secs.parse::<u64>().unwrap_or(0), frac.to_owned())
    };
    let (a_secs, a_frac) = split(ts);
    let (b_secs, b_frac) = split(cursor);
    if a_secs != b_secs {
        return a_secs > b_secs;
    }
    let width = a_frac.len().max(b_frac.len());
    format!("{a_frac:0<width$}") > format!("{b_frac:0<width$}")
}

/// One discovery pass over a Slack export root: the items past the
/// stored cursors, plus the cursor each allowlisted channel would
/// advance to if the run completes. Channels whose file could not be
/// read as messages (secret-tier or oversize) contribute a held item
/// and do NOT advance — their messages stay unread and re-offered.
pub struct SlackDiscovery {
    pub items: Vec<DiscoveredItem>,
    pub next_cursors: BTreeMap<String, String>,
}

pub fn discover_slack_delta(
    root: &Path,
    allowlist: &HashSet<String>,
    cursors: &SlackCursors,
    mut classify_sensitivity: impl FnMut(&Path) -> Tier,
) -> Result<SlackDiscovery> {
    let root = std::fs::canonicalize(root).map_err(|e| {
        Error::backend(format!(
            "slack leg: resolving root {}: {e}",
            root.display()
        ))
    })?;
    let mut channel_dirs: Vec<PathBuf> = Vec::new();
    let entries = std::fs::read_dir(&root).map_err(|e| {
        Error::backend(format!(
            "slack leg: listing root {}: {e}",
            root.display()
        ))
    })?;
    for entry in entries {
        let entry = entry.map_err(|e| Error::backend(format!("slack leg: listing: {e}")))?;
        let path = entry.path();
        if path.is_dir() {
            channel_dirs.push(path);
        }
    }
    channel_dirs.sort();

    let mut items = Vec::new();
    let mut next_cursors: BTreeMap<String, String> = BTreeMap::new();
    for channel_dir in channel_dirs {
        let Some(channel) = channel_dir
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned)
        else {
            continue;
        };
        // The allowlist check happens on the directory name, before
        // any file under the channel is listed or opened.
        if !allowlist.contains(&channel) {
            continue;
        }
        let cursor = cursors.channels.get(&channel).cloned();
        let mut files: Vec<PathBuf> = Vec::new();
        let entries = std::fs::read_dir(&channel_dir).map_err(|e| {
            Error::backend(format!(
                "slack leg: listing channel {}: {e}",
                channel_dir.display()
            ))
        })?;
        for entry in entries {
            let entry =
                entry.map_err(|e| Error::backend(format!("slack leg: listing channel: {e}")))?;
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "json") {
                files.push(path);
            }
        }
        files.sort();

        let mut channel_max: Option<String> = cursor.clone();
        let mut channel_blocked = false;
        for path in files {
            let metadata = std::fs::symlink_metadata(&path).map_err(|e| {
                Error::backend(format!("slack leg: stat {}: {e}", path.display()))
            })?;
            if !metadata.is_file() || metadata.file_type().is_symlink() {
                continue;
            }
            let sensitivity = classify_sensitivity(&path);
            if sensitivity == Tier::Secret || metadata.len() > crate::sweep::OVERSIZE_BYTES {
                // Held without reading: no message in this file was
                // seen, so the channel cursor must not pass it.
                channel_blocked = true;
                items.push(DiscoveredItem {
                    facts: CandidateFacts {
                        source_ref: format!("slack:{channel}:{}", path.display()),
                        bytes: metadata.len(),
                        secret_tier: sensitivity == Tier::Secret,
                        ..CandidateFacts::default()
                    },
                    text: String::new(),
                    sensitivity,
                });
                continue;
            }
            let text = std::fs::read_to_string(&path).map_err(|e| {
                Error::backend(format!("slack leg: reading {}: {e}", path.display()))
            })?;
            let messages: Vec<serde_json::Value> = serde_json::from_str(&text).map_err(|e| {
                Error::backend(format!(
                    "slack leg: parsing {} as a Slack daily export: {e}",
                    path.display()
                ))
            })?;
            for message in &messages {
                let Some(ts) = message.get("ts").and_then(|v| v.as_str()) else {
                    continue;
                };
                if let Some(cursor) = &cursor
                    && !ts_after(ts, cursor)
                {
                    continue;
                }
                if channel_max
                    .as_deref()
                    .is_none_or(|max| ts_after(ts, max))
                {
                    channel_max = Some(ts.to_owned());
                }
                let body = message.to_string();
                let address = blake3::hash(body.as_bytes()).to_hex().to_string();
                let bot_or_heartbeat = message.get("bot_id").is_some_and(|v| !v.is_null())
                    || message.get("subtype").and_then(|v| v.as_str()) == Some("bot_message")
                    || message.get("bot").and_then(|v| v.as_bool()) == Some(true)
                    || message.get("heartbeat").and_then(|v| v.as_bool()) == Some(true);
                items.push(DiscoveredItem {
                    facts: CandidateFacts {
                        source_ref: format!("slack:{channel}:{ts}"),
                        bytes: body.len() as u64,
                        content_address: Some(address),
                        secret_tier: false,
                        terminal: true,
                        has_substance: message
                            .get("text")
                            .and_then(|v| v.as_str())
                            .is_some_and(|s| !s.trim().is_empty()),
                        bot_or_heartbeat,
                        allowlisted: true,
                        ..CandidateFacts::default()
                    },
                    text: body,
                    sensitivity,
                });
            }
        }
        if !channel_blocked
            && let Some(max) = channel_max
            && cursors.channels.get(&channel).map(String::as_str) != Some(max.as_str())
        {
            next_cursors.insert(channel, max);
        }
    }
    Ok(SlackDiscovery {
        items,
        next_cursors,
    })
}

/// A planned Slack run: the `chat-logs` [`RunRequest`] for
/// `atlas-sweep run-once`, the discovered items behind it, and the
/// cursors to persist if — and only if — the run completes.
pub struct SlackRunPlan {
    pub request: RunRequest,
    pub items: Vec<DiscoveredItem>,
    pub next_cursors: BTreeMap<String, String>,
}

/// Build the run-once request for one Slack delta. Planning writes
/// nothing: no cursor file, no sweep state. The caller supplies the
/// §4 `measurements` for the run, exactly as for any other class —
/// the leg does not invent host readings.
#[allow(clippy::too_many_arguments)]
pub fn plan_slack_run(
    state_dir: &Path,
    root: &Path,
    allowlist: &HashSet<String>,
    host: &str,
    run_id: &str,
    batch_id: &str,
    at: &str,
    now_unix: u64,
    measurements: Measurements,
    classify_sensitivity: impl FnMut(&Path) -> Tier,
) -> Result<SlackRunPlan> {
    let cursors = load_cursors(state_dir)?;
    let discovery = discover_slack_delta(root, allowlist, &cursors, classify_sensitivity)?;
    let request = RunRequest {
        run_id: run_id.to_owned(),
        batch_id: batch_id.to_owned(),
        source_class: SourceClass::ChatLogs,
        host: host.to_owned(),
        at: at.to_owned(),
        now_unix,
        candidates: discovery
            .items
            .iter()
            .map(|item| item.facts.clone())
            .collect(),
        item_failures: Vec::new(),
        measurements,
        envelope: Vec::new(),
        embed_usd: 0.0,
        embedding_ledger_ref: None,
        embedding_ledger: None,
        embed_usd_median: None,
    };
    Ok(SlackRunPlan {
        request,
        items: discovery.items,
        next_cursors: discovery.next_cursors,
    })
}

/// Dry run: what a run over the current delta would stage, hold, or
/// reject — one line per candidate, decided by the same #6019 filter
/// and the landed set already in sweep state. Writes nothing.
#[allow(clippy::too_many_arguments)]
pub fn dry_run_slack(
    state_dir: &Path,
    root: &Path,
    allowlist: &HashSet<String>,
    host: &str,
    classify_sensitivity: impl FnMut(&Path) -> Tier,
) -> Result<Vec<String>> {
    let plan = plan_slack_run(
        state_dir,
        root,
        allowlist,
        host,
        "dry-run",
        "dry-run",
        "",
        0,
        Measurements::default(),
        classify_sensitivity,
    )?;
    let landed: HashSet<String> = load_state(state_dir)?.landed.into_iter().collect();
    Ok(plan
        .items
        .iter()
        .map(|item| {
            let verdict = match filter_candidate(SourceClass::ChatLogs, &item.facts, &landed) {
                FilterOutcome::Accept => "would stage",
                FilterOutcome::Reject(code) => {
                    return format!("would reject ({}) {}", code.name(), item.facts.source_ref);
                }
                FilterOutcome::Hold(Some(code)) => {
                    return format!("would hold ({}) {}", code.name(), item.facts.source_ref);
                }
                FilterOutcome::Hold(None) => "would hold",
                FilterOutcome::Skip => "would skip",
            };
            format!("{verdict} {}", item.facts.source_ref)
        })
        .collect())
}

/// Execute one planned run through the sweep core. The channel
/// cursors advance only when the run completes — its manifest is
/// durable in sweep state at that point (#6019 §6). Any other status
/// (paused, aborted, guardrail-stopped, overlap-skipped) leaves the
/// cursors untouched so the same delta is re-offered next run.
pub fn run_slack_once(state_dir: &Path, plan: &SlackRunPlan) -> Result<RunOutcome> {
    let outcome = run_once(state_dir, &plan.request)?;
    if outcome.status == RunStatus::Completed && !plan.next_cursors.is_empty() {
        let mut cursors = load_cursors(state_dir)?;
        for (channel, ts) in &plan.next_cursors {
            cursors.channels.insert(channel.clone(), ts.clone());
        }
        save_cursors(state_dir, &cursors)?;
    }
    Ok(outcome)
}
