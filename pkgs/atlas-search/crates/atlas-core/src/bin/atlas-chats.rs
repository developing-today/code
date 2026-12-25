//! atlas-chats — the chats leg of Atlas continuous ingestion (#18762,
//! slice E4 of #9097): Muse and Claude export drop dirs as session-logs
//! candidates for the #6019 sweep runner.
//!
//! Usage: `atlas-chats --state-dir DIR <action> [flags]`
//! (`--help` prints the usage text, `--version` the version; both exit
//! 0; a usage error exits 2, a failed run 1.)
//!
//! Actions:
//!
//! ```text
//! request  --host HOST DROPS [--settle-secs N]
//!     Print the RunRequest this leg would hand the runner (the request
//!     `atlas-sweep run-once` takes). Reads the drops, writes nothing.
//! dry-run  DROPS [--since-unix S] [--settle-secs N]
//!     Print what each candidate would do in the sweep. Writes nothing.
//! run      --host HOST --stage-db DB --unit UNIT DROPS
//!          [--since-unix S] [--settle-secs N]
//!     Discover from the stored cursor, run the sweep (staging each
//!     accepted conversation), then advance the cursor only if the run
//!     completed.
//! ```
//!
//! `DROPS` is one or more `--muse ROOT` and `--claude-export ROOT`.
//! The first `run` in a state dir needs `--since-unix S`: files older
//! than S are left alone, because a pass over every export ever dropped
//! is a backfill, which needs approval (#6019 section 6). `--since-unix`
//! only seeds a new cursor.
//!
//! Nothing here creates a schedule, timer or webhook (gated on #7969).

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use atlas_core::chats_sweep::{
    CURSOR_FILE, ChatsCursor, ChatsDrop, ChatsDropKind, ChatsRunSpec, DEFAULT_SETTLE_SECS,
    build_run_request, classify_by_secret_patterns, discover_chats, dry_run_chats_sweep,
    load_cursor, run_chats_sweep, save_cursor,
};
use atlas_core::sweep::{Measurements, RunStatus, load_state};

const USAGE: &str = "usage: atlas-chats --state-dir DIR <action> ...\n  \
    actions: request --host HOST DROPS [--settle-secs N] | \
    dry-run DROPS [--since-unix S] [--settle-secs N] | \
    run --host HOST --stage-db DB --unit UNIT DROPS [--since-unix S] [--settle-secs N]\n  \
    DROPS: one or more --muse ROOT and --claude-export ROOT";

/// A usage error (exit 2) or a failed run (exit 1).
enum Failure {
    Usage(String),
    Run(String),
}

fn usage(msg: impl Into<String>) -> Failure {
    Failure::Usage(msg.into())
}

fn run_err(msg: impl std::fmt::Display) -> Failure {
    Failure::Run(msg.to_string())
}

#[derive(Default)]
struct Args {
    drops: Vec<ChatsDrop>,
    host: Option<String>,
    stage_db: Option<PathBuf>,
    unit: Option<String>,
    since_unix: Option<i64>,
    settle_secs: Option<u64>,
}

fn parse_args(raw: &[String]) -> Result<Args, Failure> {
    let mut args = Args::default();
    let mut it = raw.iter();
    while let Some(flag) = it.next() {
        let mut value = || {
            it.next()
                .cloned()
                .ok_or_else(|| usage(format!("{flag} needs a value")))
        };
        match flag.as_str() {
            "--muse" | "--claude-export" => {
                let kind = if flag == "--muse" {
                    ChatsDropKind::Muse
                } else {
                    ChatsDropKind::ClaudeExport
                };
                args.drops.push(ChatsDrop {
                    kind,
                    root: PathBuf::from(value()?),
                });
            }
            "--host" => args.host = Some(value()?),
            "--stage-db" => args.stage_db = Some(PathBuf::from(value()?)),
            "--unit" => args.unit = Some(value()?),
            "--since-unix" => {
                args.since_unix = Some(
                    value()?
                        .parse()
                        .map_err(|e| usage(format!("--since-unix: {e}")))?,
                );
            }
            "--settle-secs" => {
                args.settle_secs = Some(
                    value()?
                        .parse()
                        .map_err(|e| usage(format!("--settle-secs: {e}")))?,
                );
            }
            other => return Err(usage(format!("unknown argument {other:?}"))),
        }
    }
    if args.drops.is_empty() {
        return Err(usage(
            "give at least one --muse ROOT or --claude-export ROOT",
        ));
    }
    Ok(args)
}

fn now_unix() -> Result<u64, Failure> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .map_err(|e| run_err(format!("clock: {e}")))
}

fn parent_or_dot(path: &Path) -> PathBuf {
    path.parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

/// The nearest existing directory at or above a drop root, for the
/// source-volume probe.
fn probe_dir(root: &Path) -> PathBuf {
    let mut dir = root.to_path_buf();
    loop {
        if dir.is_dir() {
            return dir;
        }
        match dir.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => dir = parent.to_path_buf(),
            _ => return PathBuf::from("."),
        }
    }
}

/// The cursor this invocation reads from: the stored one, or a fresh one
/// seeded with `--since-unix` (which only a state dir without a cursor
/// accepts).
fn effective_cursor(state_dir: &Path, since_unix: Option<i64>) -> Result<ChatsCursor, Failure> {
    let has_cursor = state_dir.join(CURSOR_FILE).exists();
    match (has_cursor, since_unix) {
        (true, Some(_)) => Err(usage(
            "--since-unix only seeds a new cursor; this state dir already has one",
        )),
        (true, None) => load_cursor(state_dir).map_err(run_err),
        (false, since) => Ok(ChatsCursor {
            since_unix: since,
            ..ChatsCursor::default()
        }),
    }
}

fn request(state_dir: &Path, args: Args) -> Result<String, Failure> {
    let host = args
        .host
        .ok_or_else(|| usage("request needs --host HOST"))?;
    let cursor = effective_cursor(state_dir, args.since_unix)?;
    let state = load_state(state_dir).map_err(run_err)?;
    let now = now_unix()?;
    let settle = args.settle_secs.unwrap_or(DEFAULT_SETTLE_SECS);
    let dead: std::collections::HashSet<String> = state.dead_letters.iter().cloned().collect();
    let discovery = discover_chats(
        &args.drops,
        &cursor,
        &dead,
        now,
        settle,
        classify_by_secret_patterns,
    )
    .map_err(run_err)?;
    let spec = ChatsRunSpec {
        run_id: format!("chats-{now}"),
        batch_id: format!("chats-{now}"),
        host,
        at: atlas_core::classify::iso_now(now),
        now_unix: now,
        settle_secs: settle,
        measurements: Measurements::default(),
        envelope: Vec::new(),
    };
    serde_json::to_string_pretty(&build_run_request(&spec, &discovery)).map_err(run_err)
}

fn dry_run(state_dir: &Path, args: Args) -> Result<String, Failure> {
    let cursor = effective_cursor(state_dir, args.since_unix)?;
    let settle = args.settle_secs.unwrap_or(DEFAULT_SETTLE_SECS);
    let (lines, discovery) = dry_run_chats_sweep(
        state_dir,
        &args.drops,
        &cursor,
        now_unix()?,
        settle,
        classify_by_secret_patterns,
    )
    .map_err(run_err)?;
    let doc = serde_json::json!({
        "dry_run": true,
        "decisions": lines,
        "unchanged_files": discovery.unchanged,
        "touched_files": discovery.touched.iter().map(|f| &f.path).collect::<Vec<_>>(),
        "gone": discovery.gone,
        "item_failures": discovery.item_failures,
        "dead_lettered": discovery.dead_lettered,
    });
    Ok(doc.to_string())
}

fn run(state_dir: &Path, args: Args) -> Result<String, Failure> {
    let host = args.host.ok_or_else(|| usage("run needs --host HOST"))?;
    let stage_db = args
        .stage_db
        .ok_or_else(|| usage("run needs --stage-db DB (or use dry-run)"))?;
    let unit = args
        .unit
        .ok_or_else(|| usage("run needs --unit UNIT (or use dry-run)"))?;
    let has_cursor = state_dir.join(CURSOR_FILE).exists();
    if !has_cursor && args.since_unix.is_none() {
        return Err(usage(
            "the first run needs --since-unix S; a pass over every export ever dropped is a \
             backfill, which needs approval (#6019 section 6)",
        ));
    }
    let cursor = effective_cursor(state_dir, args.since_unix)?;
    let now = now_unix()?;
    let measurements = atlas_core::sweep_probe::HostProbe::begin(
        &probe_dir(&args.drops[0].root),
        &parent_or_dot(&stage_db),
    )
    .and_then(|probe| probe.finish(0, 0, 0))
    .map_err(run_err)?;
    if !has_cursor {
        save_cursor(state_dir, &cursor).map_err(run_err)?;
    }
    let mut conn = rusqlite::Connection::open(&stage_db)
        .map_err(|e| run_err(format!("open {}: {e}", stage_db.display())))?;
    let spec = ChatsRunSpec {
        run_id: format!("chats-{now}"),
        batch_id: format!("chats-{now}"),
        host,
        at: atlas_core::classify::iso_now(now),
        now_unix: now,
        settle_secs: args.settle_secs.unwrap_or(DEFAULT_SETTLE_SECS),
        measurements,
        envelope: Vec::new(),
    };
    let result = run_chats_sweep(
        state_dir,
        &args.drops,
        &mut conn,
        &unit,
        &spec,
        classify_by_secret_patterns,
    )
    .map_err(run_err)?;
    if result.outcome.status == RunStatus::OverlapSkip {
        return Ok("overlap-skip".to_string());
    }
    let doc = serde_json::json!({
        "status": format!("{:?}", result.outcome.status),
        "records": result.outcome.records,
        "report": result.outcome.report,
        "alerts": result.outcome.alerts,
        "files_before": result.cursor_before.files.len(),
        "files_after": result.cursor_after.files.len(),
        "gone": result.gone,
        "dead_lettered": result.dead_lettered,
    });
    Ok(doc.to_string())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!(
            "atlas-chats {}",
            atlas_core::version::version_string(env!("CARGO_PKG_VERSION"))
        );
        return ExitCode::SUCCESS;
    }
    let mut state_dir: Option<PathBuf> = None;
    let mut rest: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--state-dir" {
            state_dir = args.get(i + 1).map(PathBuf::from);
            i += 2;
        } else {
            rest.push(args[i].clone());
            i += 1;
        }
    }
    let result = (|| {
        let state_dir = state_dir.ok_or_else(|| usage("missing --state-dir DIR"))?;
        let (action, action_args) = rest
            .split_first()
            .ok_or_else(|| usage("missing action (request|dry-run|run)"))?;
        let parsed = parse_args(action_args)?;
        match action.as_str() {
            "request" => request(&state_dir, parsed),
            "dry-run" => dry_run(&state_dir, parsed),
            "run" => run(&state_dir, parsed),
            other => Err(usage(format!("unknown action {other:?}"))),
        }
    })();
    match result {
        Ok(out) => {
            println!("{out}");
            ExitCode::SUCCESS
        }
        Err(Failure::Usage(msg)) => {
            eprintln!("atlas-chats: usage: {msg}\n{USAGE}");
            ExitCode::from(2)
        }
        Err(Failure::Run(msg)) => {
            eprintln!("atlas-chats: {msg}");
            ExitCode::FAILURE
        }
    }
}
