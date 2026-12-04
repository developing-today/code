//! CI history leg of the Atlas continuous-ingestion design (#18766,
//! slice E8 of `doc/2026-12-03T03-25-00Z_design_atlas_continuous_ingestion_9097/`).
//!
//! The leg stages CI run history as statistics (the #6019 `statistics`
//! class): per-day rollups by workflow, plus failure summaries that
//! link the run they came from. Raw logs are never read or staged —
//! the input records carry run metadata only, and any log-shaped
//! field on a record is ignored, never copied into a rollup.
//!
//! Shape, following the design's §3 CI-history row and §8's slice
//! contract (a `run-once` request builder, a dry run, fixtures):
//!
//! - Discovery reads workflow-run export files (`*.jsonl`, one
//!   GitHub-shaped run record per line) under a watched root. The
//!   cursor is the workflow run id: a run participates only when its
//!   id is above the stored cursor, and the cursor advances only
//!   over runs a completed run actually staged (the caller advances
//!   it after the batch manifest is durable, #6019 §6).
//! - Records group by (repo, workflow, UTC day of `created_at`). A
//!   day is staged only when its period has closed (the day is
//!   strictly before the caller-supplied current day) and every run
//!   in the group is `completed`. A group with a still-open day or a
//!   non-final run is HELD: it is reported in the discovery's `held`
//!   list, never placed in a run request, and re-offered by the next
//!   discovery once it finalizes.
//! - When several export files cover the same group, the newest file
//!   (by mtime, ties broken by sorted path order, as in the statistics
//!   adapter) is the final version; the older files' records form a
//!   superseded draft candidate, which the sweep filter rejects with
//!   `superseded-version`.
//! - Secret-tier and oversize export files are never read; each
//!   surfaces as one held candidate so the sweep filter records the
//!   `secret-tier-held` hold (secret) or the `oversize` reject.
//! - A `workflow_run` completion may nudge the leg early
//!   ([`workflow_run_nudge`]); the nudge is the design §2 shape
//!   `{class, host, stream, hint, at}` and carries no content.
//!
//! The leg creates and enables no schedule; the daily slot stays
//! gated on #7969.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::shards::Tier;
use crate::sweep::{CandidateFacts, OVERSIZE_BYTES, RunRequest, SourceClass};
use crate::sweep_adapters::DiscoveredItem;

/// Schema tag carried by every staged CI-history rollup.
pub const CI_HISTORY_SCHEMA: &str = "atlas-ci-history-rollup/v1";

/// Conclusions whose runs get a failure summary linking the run.
/// Anything else (success, cancelled, skipped, neutral) is counted
/// in the rollup but not summarized.
const FAILURE_CONCLUSIONS: [&str; 4] =
    ["failure", "timed_out", "action_required", "startup_failure"];

/// One workflow-run record, the leg's input unit. Parsed from one
/// JSONL line of an export file; unknown fields (including any
/// log-shaped field) are ignored by construction.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CiRunRecord {
    pub run_id: u64,
    pub repo: String,
    pub workflow: String,
    /// GitHub run status (`completed`, `in_progress`, `queued`, ...).
    pub status: String,
    pub conclusion: Option<String>,
    /// UTC day (`YYYY-MM-DD`) taken from `created_at`.
    pub day: String,
    /// Link to the run (`html_url`), carried into failure summaries.
    pub url: String,
}

/// Parse one workflow-run record from its JSON value. `repo` is read
/// from a top-level `repo` string or `repository.full_name`;
/// `workflow` from `name` or `workflow`. A record with no usable id,
/// repo, workflow, status or `created_at` day is a fatal parse error,
/// matching the other adapters' stance on malformed source files.
pub fn parse_ci_run_record(value: &serde_json::Value) -> Result<CiRunRecord> {
    let run_id = value
        .get("id")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| Error::fatal("ci history: run record has no numeric id"))?;
    let repo = value
        .get("repo")
        .and_then(|v| v.as_str())
        .map(str::to_owned)
        .or_else(|| {
            value
                .get("repository")
                .and_then(|r| r.get("full_name"))
                .and_then(|v| v.as_str())
                .map(str::to_owned)
        })
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::fatal("ci history: run record has no repo"))?;
    let workflow = value
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::to_owned)
        .or_else(|| {
            value
                .get("workflow")
                .and_then(|v| v.as_str())
                .map(str::to_owned)
        })
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::fatal("ci history: run record has no workflow name"))?;
    let status = value
        .get("status")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::fatal("ci history: run record has no status"))?
        .to_owned();
    let conclusion = value
        .get("conclusion")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let created_at = value
        .get("created_at")
        .and_then(|v| v.as_str())
        .ok_or_else(|| Error::fatal("ci history: run record has no created_at"))?;
    let day = created_at.get(..10).ok_or_else(|| {
        Error::fatal(format!(
            "ci history: created_at {created_at:?} has no day prefix"
        ))
    })?;
    let day_bytes = day.as_bytes();
    if day_bytes.len() != 10
        || day_bytes[4] != b'-'
        || day_bytes[7] != b'-'
        || !day_bytes
            .iter()
            .enumerate()
            .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit())
    {
        return Err(Error::fatal(format!(
            "ci history: created_at {created_at:?} does not start with a YYYY-MM-DD day"
        )));
    }
    let url = value
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_owned();
    Ok(CiRunRecord {
        run_id,
        repo,
        workflow,
        status,
        conclusion,
        day: day.to_owned(),
        url,
    })
}

/// The leg's stored cursor: the highest workflow run id a completed
/// run has staged. Delta-only reads start strictly above it.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct CiHistoryCursor {
    pub through_run_id: u64,
}

/// What one discovery pass found: stageable candidates for the next
/// run request, held groups (open day or non-final runs) that stay
/// out of the request, and the run ids the stageable candidates
/// cover (the input to [`advance_cursor`]).
#[derive(Clone, Debug, Default)]
pub struct CiHistoryDiscovery {
    pub items: Vec<DiscoveredItem>,
    pub held: Vec<DiscoveredItem>,
    pub staged_run_ids: Vec<u64>,
}

/// Advance the cursor over exactly the runs a discovery staged. The
/// caller invokes this only after the run's manifest is durable;
/// re-running discovery with the advanced cursor stages nothing new.
#[must_use]
pub fn advance_cursor(cursor: &CiHistoryCursor, discovery: &CiHistoryDiscovery) -> CiHistoryCursor {
    let through = discovery
        .staged_run_ids
        .iter()
        .copied()
        .max()
        .unwrap_or(cursor.through_run_id);
    CiHistoryCursor {
        through_run_id: through.max(cursor.through_run_id),
    }
}

/// Build the staged text for one (repo, workflow, day) group: counts
/// by conclusion plus one failure summary per failed run, linking
/// the run. Only completed runs belong in a rollup; the caller
/// guarantees that. No raw log content exists in the input records,
/// and none is invented here.
#[must_use]
pub fn build_rollup(repo: &str, workflow: &str, day: &str, records: &[CiRunRecord]) -> String {
    let mut conclusions = BTreeMap::<String, u64>::new();
    let mut failure_summaries = Vec::new();
    let mut sorted: Vec<&CiRunRecord> = records.iter().collect();
    sorted.sort_by_key(|record| record.run_id);
    for record in sorted {
        let conclusion = record.conclusion.as_deref().unwrap_or("unknown");
        *conclusions.entry(conclusion.to_owned()).or_default() += 1;
        if FAILURE_CONCLUSIONS.contains(&conclusion) {
            failure_summaries.push(serde_json::json!({
                "run_id": record.run_id,
                "conclusion": conclusion,
                "url": record.url,
            }));
        }
    }
    serde_json::json!({
        "schema": CI_HISTORY_SCHEMA,
        "repo": repo,
        "workflow": workflow,
        "day": day,
        "runs": records.len(),
        "conclusions": conclusions,
        "failure_summaries": failure_summaries,
    })
    .to_string()
}

fn rollup_source_ref(repo: &str, workflow: &str, day: &str) -> String {
    format!("ci-history://{repo}/{workflow}/{day}")
}

/// Discover CI-history candidates from the export files under `root`
/// (see the module docs for the grouping, final-version, hold and
/// cursor rules). `today` is the caller's current UTC day
/// (`YYYY-MM-DD`); lexical comparison decides whether a day's period
/// has closed. Traversal is deterministic and never follows symlinks.
pub fn discover_ci_history(
    root: &Path,
    today: &str,
    cursor: &CiHistoryCursor,
    mut classify_sensitivity: impl FnMut(&Path) -> Tier,
) -> Result<CiHistoryDiscovery> {
    let root = std::fs::canonicalize(root).map_err(|e| {
        Error::backend(format!(
            "ci history: resolving root {}: {e}",
            root.display()
        ))
    })?;
    let mut files = Vec::new();
    collect_files(&root, &mut files)?;
    files.retain(|path| path.extension().is_some_and(|ext| ext == "jsonl"));
    files.sort();

    // (repo, workflow, day) -> (file index, records) per contributing file.
    type GroupKey = (String, String, String);
    let mut groups: BTreeMap<GroupKey, BTreeMap<usize, Vec<CiRunRecord>>> = BTreeMap::new();
    let mut discovery = CiHistoryDiscovery::default();

    for (file_index, path) in files.iter().enumerate() {
        let source_ref = path.to_string_lossy().into_owned();
        let metadata = std::fs::symlink_metadata(path)
            .map_err(|e| Error::backend(format!("ci history: stat {}: {e}", path.display())))?;
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            continue;
        }
        let sensitivity = classify_sensitivity(path);
        let mut bytes = metadata.len();
        if sensitivity == Tier::Secret || bytes > OVERSIZE_BYTES {
            // Never read held or oversize source data; surface one
            // candidate per file so the sweep filter records the hold
            // or reject against the file itself.
            discovery.held.push(DiscoveredItem {
                facts: CandidateFacts {
                    source_ref,
                    bytes,
                    secret_tier: sensitivity == Tier::Secret,
                    ..CandidateFacts::default()
                },
                text: String::new(),
                sensitivity,
            });
            continue;
        }
        let file = open_export_file(path, &root)?;
        let mut bounded = file.take(OVERSIZE_BYTES + 1);
        let mut contents = Vec::with_capacity(bytes as usize);
        bounded
            .read_to_end(&mut contents)
            .map_err(|e| Error::backend(format!("ci history: reading {}: {e}", path.display())))?;
        bytes = contents.len() as u64;
        if bytes > OVERSIZE_BYTES {
            discovery.held.push(DiscoveredItem {
                facts: CandidateFacts {
                    source_ref,
                    bytes,
                    ..CandidateFacts::default()
                },
                text: String::new(),
                sensitivity,
            });
            continue;
        }
        let text = String::from_utf8(contents).map_err(|e| {
            Error::backend(format!(
                "ci history: decoding {} as UTF-8: {e}",
                path.display()
            ))
        })?;
        for (line_no, line) in text.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let value: serde_json::Value = serde_json::from_str(line).map_err(|e| {
                Error::backend(format!(
                    "ci history: parsing {} line {}: {e}",
                    path.display(),
                    line_no + 1
                ))
            })?;
            let record = parse_ci_run_record(&value).map_err(|e| {
                Error::fatal(format!(
                    "ci history: {} line {}: {e}",
                    path.display(),
                    line_no + 1
                ))
            })?;
            if record.run_id <= cursor.through_run_id {
                continue;
            }
            groups
                .entry((
                    record.repo.clone(),
                    record.workflow.clone(),
                    record.day.clone(),
                ))
                .or_default()
                .entry(file_index)
                .or_default()
                .push(record);
        }
    }

    for ((repo, workflow, day), by_file) in groups {
        let newest_file = *by_file.keys().max().unwrap_or(&0);
        let final_records = by_file.get(&newest_file).cloned().unwrap_or_default();
        let superseded_records: Vec<CiRunRecord> = by_file
            .iter()
            .filter(|(index, _)| **index != newest_file)
            .flat_map(|(_, records)| records.iter().cloned())
            .collect();
        if !superseded_records.is_empty() {
            let text = build_rollup(&repo, &workflow, &day, &superseded_records);
            let address = blake3::hash(text.as_bytes()).to_hex().to_string();
            discovery.items.push(DiscoveredItem {
                facts: CandidateFacts {
                    source_ref: format!(
                        "{}#superseded-draft",
                        rollup_source_ref(&repo, &workflow, &day)
                    ),
                    bytes: text.len() as u64,
                    content_address: Some(address),
                    final_version: false,
                    ..CandidateFacts::default()
                },
                text,
                sensitivity: Tier::Internal,
            });
        }
        let period_closed = day.as_str() < today;
        let all_final = final_records
            .iter()
            .all(|record| record.status == "completed");
        let text = build_rollup(&repo, &workflow, &day, &final_records);
        if period_closed && all_final {
            let address = blake3::hash(text.as_bytes()).to_hex().to_string();
            discovery
                .staged_run_ids
                .extend(final_records.iter().map(|record| record.run_id));
            discovery.items.push(DiscoveredItem {
                facts: CandidateFacts {
                    source_ref: rollup_source_ref(&repo, &workflow, &day),
                    bytes: text.len() as u64,
                    content_address: Some(address),
                    final_version: true,
                    ..CandidateFacts::default()
                },
                text,
                sensitivity: Tier::Internal,
            });
        } else {
            // Held, not staged: the day is still open or a run in it
            // has not finalized. The candidate carries no staged text
            // and stays out of every run request until a later
            // discovery finds the group final.
            discovery.held.push(DiscoveredItem {
                facts: CandidateFacts {
                    source_ref: rollup_source_ref(&repo, &workflow, &day),
                    bytes: text.len() as u64,
                    final_version: false,
                    partial_write: true,
                    ..CandidateFacts::default()
                },
                text: String::new(),
                sensitivity: Tier::Internal,
            });
        }
    }
    discovery
        .items
        .sort_by(|a, b| a.facts.source_ref.cmp(&b.facts.source_ref));
    discovery
        .held
        .sort_by(|a, b| a.facts.source_ref.cmp(&b.facts.source_ref));
    discovery.staged_run_ids.sort_unstable();
    Ok(discovery)
}

/// The leg's `run-once` request builder: a `statistics`-class request
/// carrying exactly the discovery's stageable candidates. Held groups
/// are excluded by construction, so a run can never stage an open
/// period or a non-final run.
#[must_use]
pub fn ci_history_run_request(
    run_id: &str,
    batch_id: &str,
    host: &str,
    at: &str,
    now_unix: u64,
    discovery: &CiHistoryDiscovery,
) -> RunRequest {
    RunRequest {
        run_id: run_id.to_owned(),
        batch_id: batch_id.to_owned(),
        source_class: SourceClass::Statistics,
        host: host.to_owned(),
        at: at.to_owned(),
        now_unix,
        candidates: discovery
            .items
            .iter()
            .map(|item| item.facts.clone())
            .collect(),
        item_failures: Vec::new(),
        measurements: crate::sweep::Measurements::default(),
        envelope: Vec::new(),
        embed_usd: 0.0,
        embedding_ledger_ref: None,
        embedding_ledger: None,
        embed_usd_median: None,
    }
}

/// The leg's dry run: print what a run would stage (each stageable
/// rollup's ref and summary line) and what it holds, changing
/// nothing. Pure: it reads only the discovery it is handed.
#[must_use]
pub fn ci_history_dry_run(discovery: &CiHistoryDiscovery) -> String {
    let mut out = String::new();
    for item in &discovery.items {
        if item.facts.final_version {
            out.push_str(&format!("would stage {}\n", item.facts.source_ref));
            out.push_str(&format!("  {}\n", item.text));
        } else {
            out.push_str(&format!(
                "would reject {} (superseded-version)\n",
                item.facts.source_ref
            ));
        }
    }
    for item in &discovery.held {
        let reason = if item.facts.secret_tier {
            "secret-tier-held"
        } else {
            "held (period open or run not final)"
        };
        out.push_str(&format!("{} {}\n", reason, item.facts.source_ref));
    }
    out
}

/// The design §2 nudge shape. A hook fills this in from a
/// `workflow_run` completion event; it names the changed object as a
/// hint for the run's log and carries no content — the leg always
/// reads from its own cursor for correctness.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct WorkflowRunNudge {
    /// Source class name (`statistics`).
    pub class: String,
    /// The repo the run belongs to.
    pub host: String,
    /// The workflow name.
    pub stream: String,
    /// The workflow run id, as a string hint.
    pub hint: String,
    /// ISO-8601 event time.
    pub at: String,
}

/// Build the nudge for one run record, or `None` when the run has
/// not completed (only completions nudge the leg).
#[must_use]
pub fn workflow_run_nudge(record: &CiRunRecord, at: &str) -> Option<WorkflowRunNudge> {
    if record.status != "completed" {
        return None;
    }
    Some(WorkflowRunNudge {
        class: SourceClass::Statistics.name().to_owned(),
        host: record.repo.clone(),
        stream: record.workflow.clone(),
        hint: record.run_id.to_string(),
        at: at.to_owned(),
    })
}

fn open_export_file(path: &Path, root: &Path) -> Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
        .map_err(|e| {
            Error::backend(format!(
                "ci history: opening {} safely: {e}",
                path.display()
            ))
        })?;
    #[cfg(target_os = "linux")]
    {
        let opened_path = std::fs::canonicalize(format!(
            "/proc/self/fd/{}",
            std::os::fd::AsRawFd::as_raw_fd(&file)
        ))
        .map_err(|e| {
            Error::backend(format!(
                "ci history: resolving opened file {}: {e}",
                path.display()
            ))
        })?;
        if !opened_path.starts_with(root) {
            return Err(Error::fatal(format!(
                "ci history: opened path escaped watched root: {}",
                path.display()
            )));
        }
    }
    Ok(file)
}

fn collect_files(path: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|e| Error::backend(format!("ci history: stat {}: {e}", path.display())))?;
    if metadata.file_type().is_symlink() {
        return Ok(());
    }
    if metadata.is_file() {
        out.push(path.to_path_buf());
        return Ok(());
    }
    if !metadata.is_dir() {
        return Ok(());
    }
    let entries = std::fs::read_dir(path)
        .map_err(|e| Error::backend(format!("ci history: listing {}: {e}", path.display())))?;
    for entry in entries {
        let entry = entry
            .map_err(|e| Error::backend(format!("ci history: listing {}: {e}", path.display())))?;
        collect_files(&entry.path(), out)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::provision_staging_db;
    use crate::sweep::{FilterOutcome, ReasonCode, filter_candidate, load_state};
    use crate::sweep_adapters::run_once_with_staging;
    use rusqlite::Connection;
    use std::collections::HashSet;

    fn run_line(
        id: u64,
        workflow: &str,
        status: &str,
        conclusion: Option<&str>,
        created_at: &str,
    ) -> String {
        serde_json::json!({
            "id": id,
            "name": workflow,
            "status": status,
            "conclusion": conclusion,
            "created_at": created_at,
            "html_url": format!("https://example.invalid/runs/{id}"),
            "repository": {"full_name": "developing-today/code"},
            // Log-shaped noise the leg must never stage.
            "logs": "SECRET LOG TEXT",
        })
        .to_string()
    }

    fn fixture_root(tag: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("atlas-ci-history-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("fixture dir");
        root
    }

    /// Oracle: the design §3 cursor — records at or below the cursor
    /// are invisible, staged ids advance it, and a replay against the
    /// advanced cursor stages nothing new.
    #[test]
    fn cursor_delta_and_replay_stage_nothing_new() {
        let root = fixture_root("cursor");
        std::fs::write(
            root.join("runs.jsonl"),
            [
                run_line(
                    10,
                    "ci",
                    "completed",
                    Some("success"),
                    "2026-12-01T01:00:00Z",
                ),
                run_line(
                    11,
                    "ci",
                    "completed",
                    Some("failure"),
                    "2026-12-01T02:00:00Z",
                ),
            ]
            .join("\n"),
        )
        .expect("export fixture");
        let cursor = CiHistoryCursor { through_run_id: 10 };
        let discovery = discover_ci_history(&root, "2026-12-02", &cursor, |_| Tier::Internal)
            .expect("discover");
        assert_eq!(discovery.items.len(), 1);
        assert_eq!(discovery.staged_run_ids, vec![11]);
        let rollup: serde_json::Value =
            serde_json::from_str(&discovery.items[0].text).expect("rollup json");
        assert_eq!(rollup["runs"], 1, "run 10 is below the cursor");
        assert_eq!(rollup["conclusions"]["failure"], 1);

        let advanced = advance_cursor(&cursor, &discovery);
        assert_eq!(advanced.through_run_id, 11);
        let replay = discover_ci_history(&root, "2026-12-02", &advanced, |_| Tier::Internal)
            .expect("replay discover");
        assert!(replay.items.is_empty(), "replay stages nothing new");
        assert!(replay.held.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Oracle: §2 filter outcomes for the leg's candidates — a final
    /// rollup accepts, a superseded draft rejects with
    /// `superseded-version`, and a secret-tier export is held with
    /// `secret-tier-held` without being read.
    #[test]
    fn filter_outcomes_for_final_superseded_and_secret() {
        let root = fixture_root("filter");
        std::fs::write(
            root.join("a-draft.jsonl"),
            run_line(
                20,
                "ci",
                "completed",
                Some("success"),
                "2026-12-01T01:00:00Z",
            ),
        )
        .expect("draft fixture");
        std::fs::write(
            root.join("b-final.jsonl"),
            [
                run_line(
                    20,
                    "ci",
                    "completed",
                    Some("success"),
                    "2026-12-01T01:00:00Z",
                ),
                run_line(
                    21,
                    "ci",
                    "completed",
                    Some("failure"),
                    "2026-12-01T03:00:00Z",
                ),
            ]
            .join("\n"),
        )
        .expect("final fixture");
        std::fs::write(root.join("secret.jsonl"), "never read").expect("secret fixture");
        let discovery =
            discover_ci_history(&root, "2026-12-02", &CiHistoryCursor::default(), |path| {
                if path.file_name().is_some_and(|name| name == "secret.jsonl") {
                    Tier::Secret
                } else {
                    Tier::Internal
                }
            })
            .expect("discover");
        let final_item = discovery
            .items
            .iter()
            .find(|item| item.facts.final_version)
            .expect("final rollup");
        assert_eq!(
            filter_candidate(SourceClass::Statistics, &final_item.facts, &HashSet::new()),
            FilterOutcome::Accept
        );
        let superseded = discovery
            .items
            .iter()
            .find(|item| !item.facts.final_version)
            .expect("superseded draft");
        assert_eq!(
            filter_candidate(SourceClass::Statistics, &superseded.facts, &HashSet::new()),
            FilterOutcome::Reject(ReasonCode::SupersededVersion)
        );
        let secret = discovery
            .held
            .iter()
            .find(|item| item.facts.secret_tier)
            .expect("secret candidate");
        assert!(secret.text.is_empty(), "secret export is never read");
        assert_eq!(
            filter_candidate(SourceClass::Statistics, &secret.facts, &HashSet::new()),
            FilterOutcome::Hold(Some(ReasonCode::SecretTierHeld))
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Oracle: finalized-only — a group on the current (open) day and
    /// a group containing a non-final run are held with no staged
    /// text, and neither appears in the run-once request.
    #[test]
    fn open_periods_and_nonfinal_runs_are_held_not_staged() {
        let root = fixture_root("held");
        std::fs::write(
            root.join("runs.jsonl"),
            [
                run_line(
                    30,
                    "ci",
                    "completed",
                    Some("success"),
                    "2026-12-02T01:00:00Z",
                ),
                run_line(31, "nightly", "in_progress", None, "2026-12-01T01:00:00Z"),
                run_line(
                    32,
                    "nightly",
                    "completed",
                    Some("success"),
                    "2026-12-01T02:00:00Z",
                ),
            ]
            .join("\n"),
        )
        .expect("export fixture");
        let discovery =
            discover_ci_history(&root, "2026-12-02", &CiHistoryCursor::default(), |_| {
                Tier::Internal
            })
            .expect("discover");
        assert!(discovery.items.is_empty(), "nothing is stageable yet");
        assert_eq!(discovery.held.len(), 2);
        assert!(discovery.held.iter().all(|item| item.text.is_empty()));
        let request = ci_history_run_request(
            "run-1",
            "batch-1",
            "fixture-host",
            "2026-12-02T00:00:00Z",
            1,
            &discovery,
        );
        assert!(request.candidates.is_empty());
        assert_eq!(request.source_class, SourceClass::Statistics);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Oracle: failure summaries link their run and the rollup never
    /// carries log-shaped input text.
    #[test]
    fn rollup_links_failures_and_never_stages_logs() {
        let root = fixture_root("rollup");
        std::fs::write(
            root.join("runs.jsonl"),
            [
                run_line(
                    40,
                    "ci",
                    "completed",
                    Some("failure"),
                    "2026-12-01T01:00:00Z",
                ),
                run_line(
                    41,
                    "ci",
                    "completed",
                    Some("success"),
                    "2026-12-01T02:00:00Z",
                ),
                run_line(
                    42,
                    "ci",
                    "completed",
                    Some("cancelled"),
                    "2026-12-01T03:00:00Z",
                ),
            ]
            .join("\n"),
        )
        .expect("export fixture");
        let discovery =
            discover_ci_history(&root, "2026-12-02", &CiHistoryCursor::default(), |_| {
                Tier::Internal
            })
            .expect("discover");
        assert_eq!(discovery.items.len(), 1);
        let text = &discovery.items[0].text;
        assert!(!text.contains("SECRET LOG TEXT"), "raw logs never stage");
        let rollup: serde_json::Value = serde_json::from_str(text).expect("rollup json");
        assert_eq!(rollup["schema"], CI_HISTORY_SCHEMA);
        assert_eq!(rollup["runs"], 3);
        let summaries = rollup["failure_summaries"].as_array().expect("summaries");
        assert_eq!(summaries.len(), 1, "only the failure is summarized");
        assert_eq!(summaries[0]["run_id"], 40);
        assert_eq!(summaries[0]["url"], "https://example.invalid/runs/40");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Oracle: the dry run names what would stage and what is held,
    /// and a staged run lands the rollup exactly once through the
    /// shared staging path (the retry reads back duplicate-content).
    #[test]
    fn dry_run_and_staging_land_the_rollup_once() {
        let root = fixture_root("e2e");
        let db = root.with_extension("db");
        let state_dir = root.with_extension("state");
        let _ = std::fs::remove_dir_all(&state_dir);
        let _ = std::fs::remove_file(&db);
        std::fs::write(
            root.join("runs.jsonl"),
            run_line(
                50,
                "ci",
                "completed",
                Some("failure"),
                "2026-12-01T01:00:00Z",
            ),
        )
        .expect("export fixture");
        let discovery =
            discover_ci_history(&root, "2026-12-02", &CiHistoryCursor::default(), |_| {
                Tier::Internal
            })
            .expect("discover");
        let dry = ci_history_dry_run(&discovery);
        assert!(dry.contains("would stage ci-history://developing-today/code/ci/2026-12-01"));

        provision_staging_db(&db).expect("provision staging db");
        let conn = Connection::open(&db).expect("open staging db");
        let make_request = |run_id: &str| {
            let mut req = ci_history_run_request(
                run_id,
                "batch-ci-history",
                "fixture-host",
                "2026-12-02T00:00:00Z",
                1,
                &discovery,
            );
            req.measurements = crate::sweep::Measurements {
                src_free_bytes: 20 * 1024 * 1024 * 1024,
                src_volume_bytes: 20 * 1024 * 1024 * 1024,
                stg_free_bytes: 20 * 1024 * 1024 * 1024,
                ..crate::sweep::Measurements::default()
            };
            req
        };
        let first = run_once_with_staging(
            &state_dir,
            &make_request("run-1"),
            &discovery.items,
            &conn,
            "unit-ci-history",
        )
        .expect("first run");
        assert_eq!(first.report.as_ref().expect("report").items_accepted, 1);
        let retry = run_once_with_staging(
            &state_dir,
            &make_request("run-2"),
            &discovery.items,
            &conn,
            "unit-ci-history",
        )
        .expect("retry run");
        assert_eq!(retry.report.as_ref().expect("report").items_rejected, 1);
        assert!(
            load_state(&state_dir)
                .expect("state")
                .manifest
                .iter()
                .any(|record| record.reason_code.as_deref() == Some("duplicate-content"))
        );
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM items WHERE unit_id = 'unit-ci-history'",
                [],
                |row| row.get(0),
            )
            .expect("staged count");
        assert_eq!(count, 1, "the rollup lands exactly once");
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&state_dir);
        let _ = std::fs::remove_file(&db);
    }

    /// Oracle: only a completed workflow run nudges, and the nudge
    /// carries the §2 fields with no content (no conclusion, no URL).
    #[test]
    fn nudge_only_for_completed_runs_and_carries_no_content() {
        let completed = parse_ci_run_record(&serde_json::json!({
            "id": 60, "name": "ci", "status": "completed", "conclusion": "failure",
            "created_at": "2026-12-01T01:00:00Z", "html_url": "https://example.invalid/runs/60",
            "repo": "developing-today/code"
        }))
        .expect("parse completed");
        let nudge = workflow_run_nudge(&completed, "2026-12-01T02:00:00Z").expect("nudge");
        assert_eq!(nudge.class, "statistics");
        assert_eq!(nudge.host, "developing-today/code");
        assert_eq!(nudge.stream, "ci");
        assert_eq!(nudge.hint, "60");
        let serialized = serde_json::to_string(&nudge).expect("serialize nudge");
        assert!(!serialized.contains("failure"), "nudge carries no content");
        assert!(
            !serialized.contains("example.invalid"),
            "nudge carries no content"
        );

        let open = parse_ci_run_record(&serde_json::json!({
            "id": 61, "name": "ci", "status": "in_progress", "conclusion": null,
            "created_at": "2026-12-01T01:00:00Z", "repo": "developing-today/code"
        }))
        .expect("parse open");
        assert!(workflow_run_nudge(&open, "2026-12-01T02:00:00Z").is_none());
    }
}
