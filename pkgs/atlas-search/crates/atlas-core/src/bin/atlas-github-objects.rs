//! atlas-github-objects — the GitHub objects leg of Atlas continuous
//! ingestion (#18761, slice E3 of #9097): issue and PR bodies,
//! default-branch commits and default-branch files, as `code-repo`
//! candidates for the #6019 sweep runner.
//!
//! Usage:
//!
//! ```text
//! atlas-github-objects plan --cursors CURSORS.json --sweep-state DIR
//!     --plan PLAN.json --request REQUEST.json
//!     [--repo OWNER/NAME]... [--run-id ID] [--batch-id ID] [--host HOST]
//!     [--max-blob-reads N] [--dry-run]
//! atlas-sweep --state-dir DIR run-once REQUEST.json
//! atlas-github-objects commit --cursors CURSORS.json --sweep-state DIR
//!     --plan PLAN.json
//! ```
//!
//! `plan` reads each repository from its stored cursors and writes the
//! batch plan after every repository, so an interrupted run resumes at
//! the next one when started again with the same plan file. With no
//! `--repo` it enumerates the in-scope estate (`developing-today`,
//! `developing-today-forks`, `Clustered-Computing` and `dezren39`); the
//! external set is never read. `--dry-run` prints what each candidate
//! would do in the sweep and writes nothing at all.
//!
//! `commit` advances a repository's cursors only once the sweep state
//! holds that repository's manifest records for the batch, so a run
//! that failed or never happened leaves the cursors where they were.
//!
//! Requests are sequential and the core rate limit is checked before
//! each repository and every 100 file reads; when it runs low the run
//! stops with its plan saved. A repository GitHub has access-blocked
//! (HTTP 451) or that is empty is skipped and logged; any other API
//! failure stops the run with the plan saved and a non-zero exit. A
//! tree too large for one run (`--max-blob-reads`, default 2000) is
//! recorded as incomplete, like a truncated listing, and the next run
//! walks it again without re-reading files that already landed.
//!
//! Nothing here creates a schedule, timer or webhook (gated on #7969).

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use atlas_core::github_objects::{
    CLASS, CommitObject, FileContent, IssueObject, LegPlan, ObjectCursors, RepoCursor, TreeBlob,
    TreeListing, blob_needs_read, commit_cursors, in_estate, parse_commit, parse_issue, parse_tree,
    plan_repo, skip_reason,
};
use atlas_core::sweep::{FilterOutcome, filter_candidate, load_state};
use atlas_core::sweep_probe::HostProbe;
use base64::Engine;
use serde_json::Value as Json;

const USAGE: &str = "usage: atlas-github-objects plan --cursors FILE --sweep-state DIR --plan FILE \
--request FILE [--repo OWNER/NAME]... [--run-id ID] [--batch-id ID] [--host HOST] \
[--max-blob-reads N] [--dry-run]\n       atlas-github-objects commit --cursors FILE \
--sweep-state DIR --plan FILE";

/// Stop before the core budget runs this low, leaving room for others.
const RATE_LIMIT_FLOOR: u64 = 200;
const COMMIT_PAGE: usize = 100;

#[derive(Default)]
struct Args {
    action: String,
    cursors: Option<PathBuf>,
    sweep_state: Option<PathBuf>,
    plan: Option<PathBuf>,
    request: Option<PathBuf>,
    repos: Vec<String>,
    run_id: Option<String>,
    batch_id: Option<String>,
    host: Option<String>,
    max_blob_reads: u64,
    dry_run: bool,
}

fn parse_args(raw: &[String]) -> Result<Args, String> {
    let mut args = Args {
        max_blob_reads: 2000,
        ..Args::default()
    };
    let mut it = raw.iter();
    args.action = it.next().ok_or("missing action (plan|commit)")?.clone();
    if !matches!(args.action.as_str(), "plan" | "commit") {
        return Err(format!("unknown action {:?}", args.action));
    }
    while let Some(arg) = it.next() {
        let mut value = |flag: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| format!("{flag} needs a value"))
        };
        match arg.as_str() {
            "--cursors" => args.cursors = Some(PathBuf::from(value(arg)?)),
            "--sweep-state" => args.sweep_state = Some(PathBuf::from(value(arg)?)),
            "--plan" => args.plan = Some(PathBuf::from(value(arg)?)),
            "--request" => args.request = Some(PathBuf::from(value(arg)?)),
            "--repo" => {
                let repo = value(arg)?;
                if !in_estate(&repo) {
                    return Err(format!(
                        "--repo {repo:?} is outside the in-scope estate or malformed"
                    ));
                }
                args.repos.push(repo);
            }
            "--run-id" => args.run_id = Some(value(arg)?),
            "--batch-id" => args.batch_id = Some(value(arg)?),
            "--host" => args.host = Some(value(arg)?),
            "--max-blob-reads" => {
                args.max_blob_reads = value(arg)?
                    .parse()
                    .map_err(|e| format!("--max-blob-reads: {e}"))?;
            }
            "--dry-run" => args.dry_run = true,
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    if args.cursors.is_none() || args.sweep_state.is_none() || args.plan.is_none() {
        return Err("--cursors, --sweep-state and --plan are required".into());
    }
    if args.action == "plan" && !args.dry_run && args.request.is_none() {
        return Err("plan needs --request (or --dry-run)".into());
    }
    Ok(args)
}

/// `gh api <path> [extra...]`, returning stdout.
fn gh(path: &str, extra: &[&str]) -> Result<String, String> {
    let output = Command::new("gh")
        .arg("api")
        .arg(path)
        .args(extra)
        .output()
        .map_err(|e| format!("gh api {path}: spawn failed: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "gh api {path}: exited {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    String::from_utf8(output.stdout).map_err(|e| format!("gh api {path}: non-UTF8 output: {e}"))
}

fn gh_json(path: &str) -> Result<Json, String> {
    serde_json::from_str(&gh(path, &[])?).map_err(|e| format!("gh api {path}: unparseable: {e}"))
}

/// A paginated array endpoint, one object per line via `--jq '.[]'`.
fn gh_rows(path: &str) -> Result<Vec<Json>, String> {
    gh(path, &["--paginate", "--jq", ".[]"])?
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| serde_json::from_str(l).map_err(|e| format!("gh api {path}: unparseable: {e}")))
        .collect()
}

fn check_rate_limit() -> Result<(), String> {
    let limit = gh_json("rate_limit")?;
    let core = limit.pointer("/resources/core");
    let remaining = core
        .and_then(|c| c.get("remaining"))
        .and_then(Json::as_u64)
        .ok_or("rate_limit: missing core remaining")?;
    if remaining < RATE_LIMIT_FLOOR {
        let reset = core
            .and_then(|c| c.get("reset"))
            .and_then(Json::as_u64)
            .unwrap_or(0);
        return Err(format!(
            "rate limit low ({remaining} core requests left, resets at unix {reset}); \
             plan saved, run again after the reset to resume"
        ));
    }
    Ok(())
}

/// Percent-encode a query value (branch names, timestamps).
fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

fn enumerate_estate() -> Result<Vec<String>, String> {
    let mut repos = BTreeSet::new();
    for org in [
        "developing-today",
        "developing-today-forks",
        "Clustered-Computing",
    ] {
        for row in gh_rows(&format!("orgs/{org}/repos?type=all&per_page=100"))? {
            if let Some(name) = row.get("full_name").and_then(Json::as_str) {
                repos.insert(name.to_string());
            }
        }
    }
    for row in gh_rows("user/repos?visibility=all&affiliation=owner&per_page=100")? {
        if row.pointer("/owner/login").and_then(Json::as_str) == Some("dezren39")
            && let Some(name) = row.get("full_name").and_then(Json::as_str)
        {
            repos.insert(name.to_string());
        }
    }
    Ok(repos.into_iter().filter(|r| in_estate(r)).collect())
}

fn decode_blob(value: &Json) -> Result<FileContent, String> {
    let encoded: String = value
        .get("content")
        .and_then(Json::as_str)
        .ok_or("blob: missing content")?
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if value.get("encoding").and_then(Json::as_str) != Some("base64") {
        return Err("blob: unexpected encoding".into());
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|e| format!("blob: base64: {e}"))?;
    Ok(match String::from_utf8(bytes) {
        Ok(text) if !text.contains('\0') => FileContent::Text(text),
        _ => FileContent::Binary,
    })
}

struct Fetched {
    issues: Vec<IssueObject>,
    commits: Vec<CommitObject>,
    tree: Option<(TreeListing, Vec<FileContent>)>,
}

/// Read one repository from its cursor. Errors are the gh error text.
fn fetch_repo(
    repo: &str,
    cursor: &RepoCursor,
    landed: &HashSet<String>,
    blob_budget: &mut u64,
) -> Result<Fetched, String> {
    let info = gh_json(&format!("repos/{repo}"))?;
    let full_name = info
        .get("full_name")
        .and_then(Json::as_str)
        .unwrap_or_default();
    if !full_name.eq_ignore_ascii_case(repo) {
        return Err(format!("{repo}: renamed or transferred to {full_name:?}"));
    }
    let branch = info
        .get("default_branch")
        .and_then(Json::as_str)
        .ok_or("repository has no default branch")?
        .to_string();

    let mut issues_path =
        format!("repos/{repo}/issues?state=all&sort=updated&direction=asc&per_page=100");
    if let Some(since) = cursor.issues_since() {
        issues_path.push_str(&format!("&since={}", encode(since)));
    }
    let issues = gh_rows(&issues_path)?
        .iter()
        .map(parse_issue)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    // Page the history newest first until the stored head appears.
    let mut commits = Vec::new();
    let mut head_tree: Option<String> = None;
    for page in 1.. {
        let rows = gh_json(&format!(
            "repos/{repo}/commits?sha={}&per_page={COMMIT_PAGE}&page={page}",
            encode(&branch)
        ))?;
        let rows = rows.as_array().ok_or("commits: expected an array")?;
        if page == 1 {
            head_tree = rows
                .first()
                .and_then(|r| r.pointer("/commit/tree/sha"))
                .and_then(Json::as_str)
                .map(str::to_string);
        }
        let mut found = false;
        for row in rows {
            let commit = parse_commit(row).map_err(|e| e.to_string())?;
            found = cursor.commit_head.as_deref() == Some(commit.sha.as_str());
            commits.push(commit);
            if found {
                break;
            }
        }
        if found || rows.len() < COMMIT_PAGE {
            break;
        }
    }

    let mut tree = None;
    if let Some(tree_sha) = head_tree
        && cursor.tree_needs_walk(&tree_sha)
    {
        let mut listing = parse_tree(&gh_json(&format!(
            "repos/{repo}/git/trees/{tree_sha}?recursive=1"
        ))?)
        .map_err(|e| e.to_string())?;
        let mut contents = Vec::with_capacity(listing.blobs.len());
        let mut kept: Vec<TreeBlob> = Vec::with_capacity(listing.blobs.len());
        for blob in std::mem::take(&mut listing.blobs) {
            if blob_needs_read(&blob, landed) {
                if *blob_budget == 0 {
                    // Out of budget for this run: the rest of the tree
                    // waits, and the tree stays incomplete.
                    listing.truncated = true;
                    break;
                }
                *blob_budget -= 1;
                if (*blob_budget).is_multiple_of(100) {
                    check_rate_limit()?;
                }
                contents.push(decode_blob(&gh_json(&format!(
                    "repos/{repo}/git/blobs/{}",
                    blob.sha
                ))?)?);
            } else {
                contents.push(FileContent::NotRead);
            }
            kept.push(blob);
        }
        listing.blobs = kept;
        tree = Some((listing, contents));
    }
    Ok(Fetched {
        issues,
        commits,
        tree,
    })
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn print_dry_run(plan: &atlas_core::github_objects::RepoPlan, landed: &mut HashSet<String>) {
    for facts in &plan.candidates {
        let outcome = filter_candidate(CLASS, facts, landed);
        let what = match outcome {
            FilterOutcome::Accept => {
                if let Some(address) = &facts.content_address {
                    landed.insert(address.clone());
                }
                "accept".to_string()
            }
            FilterOutcome::Reject(code) => format!("reject {}", code.name()),
            FilterOutcome::Hold(Some(code)) => format!("hold {}", code.name()),
            FilterOutcome::Hold(None) => "hold".to_string(),
            FilterOutcome::Skip => "skip".to_string(),
        };
        println!(
            "  would {what} {} ({} bytes)",
            facts.source_ref, facts.bytes
        );
    }
}

fn run_plan(args: &Args) -> Result<(), String> {
    let cursors_path = args.cursors.as_deref().expect("checked");
    let sweep_state = args.sweep_state.as_deref().expect("checked");
    let plan_path = args.plan.as_deref().expect("checked");
    let cursors = ObjectCursors::load(cursors_path).map_err(|e| e.to_string())?;
    let state = load_state(sweep_state).map_err(|e| e.to_string())?;
    let mut landed: HashSet<String> = state.landed.iter().cloned().collect();

    let now = now_unix();
    let batch_id = args
        .batch_id
        .clone()
        .unwrap_or_else(|| format!("github-objects-{now}"));
    let mut plan = if !args.dry_run && plan_path.exists() {
        let existing = LegPlan::load(plan_path).map_err(|e| e.to_string())?;
        if args
            .batch_id
            .as_deref()
            .is_some_and(|b| b != existing.batch_id)
        {
            return Err(format!(
                "{} holds uncommitted batch {}; commit it before planning another",
                plan_path.display(),
                existing.batch_id
            ));
        }
        println!("resuming batch {}", existing.batch_id);
        existing
    } else {
        LegPlan {
            run_id: args.run_id.clone().unwrap_or_else(|| batch_id.clone()),
            batch_id,
            host: args.host.clone().unwrap_or_else(|| "github".to_string()),
            at: atlas_core::classify::iso_now(now),
            now_unix: now,
            ..LegPlan::default()
        }
    };
    let probe = if args.dry_run {
        None
    } else {
        let source = cursors_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        std::fs::create_dir_all(source).map_err(|e| format!("create {}: {e}", source.display()))?;
        std::fs::create_dir_all(sweep_state)
            .map_err(|e| format!("create {}: {e}", sweep_state.display()))?;
        Some(HostProbe::begin(source, sweep_state).map_err(|e| e.to_string())?)
    };

    let repos = if args.repos.is_empty() {
        enumerate_estate()?
    } else {
        args.repos.clone()
    };
    let mut blob_budget = args.max_blob_reads;
    for repo in &repos {
        if plan.repos.contains_key(repo) || plan.skipped.contains_key(repo) {
            continue;
        }
        check_rate_limit()?;
        let cursor = cursors.cursor(repo);
        let fetched = match fetch_repo(repo, &cursor, &landed, &mut blob_budget) {
            Ok(fetched) => fetched,
            Err(error) => {
                let reason = skip_reason(&error).map(str::to_string).or_else(|| {
                    error
                        .contains("renamed or transferred")
                        .then(|| "renamed-or-transferred".to_string())
                });
                match reason {
                    Some(reason) => {
                        println!("{repo}: skipped ({reason})");
                        plan.skipped.insert(repo.clone(), reason);
                        if !args.dry_run {
                            plan.save(plan_path).map_err(|e| e.to_string())?;
                        }
                        continue;
                    }
                    None => return Err(error),
                }
            }
        };
        let tree = fetched
            .tree
            .as_ref()
            .map(|(listing, contents)| (listing, contents.as_slice()));
        let repo_plan = plan_repo(repo, &cursor, &fetched.issues, &fetched.commits, tree);
        println!(
            "{repo}: issues={} pulls={} commits={} files={} tree={}",
            repo_plan.counts.issues,
            repo_plan.counts.pulls,
            repo_plan.counts.commits,
            repo_plan.counts.files,
            if fetched.tree.is_none() {
                "unchanged"
            } else if repo_plan.tree_truncated {
                "incomplete"
            } else {
                "complete"
            }
        );
        if args.dry_run {
            print_dry_run(&repo_plan, &mut landed);
        }
        plan.repos.insert(repo.clone(), repo_plan);
        if !args.dry_run {
            plan.save(plan_path).map_err(|e| e.to_string())?;
        }
    }

    let total = plan.candidates().count();
    if args.dry_run {
        println!(
            "dry run: batch {} would offer {total} candidates; nothing written",
            plan.batch_id
        );
        return Ok(());
    }
    let measurements = probe
        .expect("not a dry run")
        .finish(plan.projected_bytes(), 0, 0)
        .map_err(|e| e.to_string())?;
    let request = plan.request(measurements, Vec::new());
    let request_path = args.request.as_deref().expect("checked");
    let text = serde_json::to_string_pretty(&request).map_err(|e| e.to_string())?;
    std::fs::write(request_path, text)
        .map_err(|e| format!("write {}: {e}", request_path.display()))?;
    println!(
        "planned batch {}: {total} candidates in {} repos, {} skipped; request {}",
        plan.batch_id,
        plan.repos.len(),
        plan.skipped.len(),
        request_path.display()
    );
    Ok(())
}

fn run_commit(args: &Args) -> Result<(), String> {
    let cursors_path = args.cursors.as_deref().expect("checked");
    let plan_path = args.plan.as_deref().expect("checked");
    let plan = LegPlan::load(plan_path).map_err(|e| e.to_string())?;
    let state =
        load_state(args.sweep_state.as_deref().expect("checked")).map_err(|e| e.to_string())?;
    let mut cursors = ObjectCursors::load(cursors_path).map_err(|e| e.to_string())?;
    let outcome = commit_cursors(&mut cursors, &plan, &state);
    cursors.save(cursors_path).map_err(|e| e.to_string())?;
    for repo in &outcome.advanced {
        println!("{repo}: cursor advanced");
    }
    for repo in &outcome.pending {
        println!(
            "{repo}: pending (batch {} not durable in the sweep state)",
            plan.batch_id
        );
    }
    if outcome.pending.is_empty() {
        std::fs::remove_file(plan_path)
            .map_err(|e| format!("remove {}: {e}", plan_path.display()))?;
        println!("batch {} committed", plan.batch_id);
    }
    Ok(())
}

fn main() -> ExitCode {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if raw.iter().any(|a| a == "--help" || a == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if raw.iter().any(|a| a == "--version" || a == "-V") {
        println!("atlas-github-objects {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let args = match parse_args(&raw) {
        Ok(args) => args,
        Err(e) => {
            eprintln!("atlas-github-objects: {e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    // A dry run writes nothing, not even the lock file.
    let _lock = if args.dry_run {
        None
    } else {
        match lock_cursors(args.cursors.as_deref().expect("checked")) {
            Ok(lock) => Some(lock),
            Err(e) => {
                eprintln!("atlas-github-objects: {e}");
                return ExitCode::FAILURE;
            }
        }
    };
    let result = if args.action == "plan" {
        run_plan(&args)
    } else {
        run_commit(&args)
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("atlas-github-objects: {e}");
            ExitCode::FAILURE
        }
    }
}

/// One run at a time per cursor file.
fn lock_cursors(cursors_path: &Path) -> Result<std::fs::File, String> {
    let mut lock_name = cursors_path.as_os_str().to_os_string();
    lock_name.push(".lock");
    if let Some(parent) = cursors_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
    }
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&lock_name)
        .map_err(|e| format!("open cursor lock: {e}"))?;
    lock.try_lock().map_err(|e| format!("lock cursors: {e}"))?;
    Ok(lock)
}
