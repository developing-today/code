//! atlas-sweep — the Atlas ingestion sweep runner CLI (#7969).
//!
//! Usage: `atlas-sweep --state-dir DIR <action> ...`
//! (`--help` prints the usage text, `--version` the version;
//! both exit 0.)
//!
//! Actions (design §6, the complete operator set this core exposes):
//!   pause-class --class CLASS --host HOST
//!   resume-class --class CLASS --host HOST
//!   run-once REQUEST.json        (an atlas_core::sweep::RunRequest)
//!   dead-letter list|retry REF|drop REF
//!   report [--run RUN_ID]        (cycle report, or one run's row)
//!   report --hooked CLASS@HOST:SLOT_SECONDS[,...]
//!                                (rows plus the `hook-silent` legs, #18767)
//!   nudge --class CLASS --host HOST --stream STREAM [--hint HINT] [--at UNIX]
//!                                (spool one content-free nudge, #18767)
//!   nudges                       (pending nudges, oldest first)
//!   opencode --db OPENCODE_DB --host HOST [--dry-run]
//!            [--stage-db STAGE_DB --unit UNIT] [--start-ms MS]
//!                                (the OpenCode leg, #18763: discover from
//!                                the stored cursor, then run and stage;
//!                                --dry-run prints decisions and writes
//!                                nothing; the first run needs --start-ms,
//!                                because a full pass is a backfill)
//!
//! The runner creates and enables NO schedule: cadence is an
//! operator/platform decision gated on Drew's go-ahead on #7969.
//! `run-once` prints its manifest records and report row as JSON;
//! an overlap with a live run prints `overlap-skip` and exits 0,
//! exactly as the §6 runbook prescribes.

use std::path::PathBuf;
use std::process::ExitCode;

use atlas_core::opencode_sweep::{
    OpencodeCursor, OpencodeRunSpec, classify_by_secret_patterns, dry_run_opencode_sweep,
    load_cursor, run_opencode_sweep, save_cursor,
};
use atlas_core::sweep::{
    RunRequest, SourceClass, cycle_report, dead_letter_drop, dead_letter_list, dead_letter_retry,
    pause_class, resume_class, run_once,
};
use atlas_core::sweep_nudge::{HookedLeg, Nudge, hook_silent_legs, pending_nudges, write_nudge};

/// Execution failure (family contract, #15766): exit 1.
fn fail(msg: &str) -> ExitCode {
    eprintln!("atlas-sweep: {msg}");
    ExitCode::FAILURE
}

/// Usage / invalid-invocation error (family contract, #15766): exit 2.
fn usage_fail(msg: &str) -> ExitCode {
    eprintln!("atlas-sweep: {msg}");
    ExitCode::from(2)
}

const USAGE: &str = "usage: atlas-sweep --state-dir DIR <action> ...\n  \
    actions: pause-class --class CLASS --host HOST | resume-class --class CLASS --host HOST | \
    run-once REQUEST.json | dead-letter list|retry REF|drop REF | \
    report [--run RUN_ID | --hooked CLASS@HOST:SLOT_SECONDS,...] | \
    nudge --class CLASS --host HOST --stream STREAM [--hint HINT] [--at UNIX] | nudges | \
    opencode --db OPENCODE_DB --host HOST [--dry-run] [--stage-db STAGE_DB --unit UNIT] [--start-ms MS]";

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// `CLASS@HOST:SLOT_SECONDS,...` -> hooked legs.
fn parse_hooked(spec: &str) -> Result<Vec<HookedLeg>, String> {
    spec.split(',')
        .filter(|s| !s.is_empty())
        .map(|leg| {
            let (pair, slot) = leg
                .rsplit_once(':')
                .ok_or_else(|| format!("hooked leg {leg:?} needs :SLOT_SECONDS"))?;
            let (class, host) = pair
                .split_once('@')
                .ok_or_else(|| format!("hooked leg {leg:?} needs CLASS@HOST"))?;
            let class = SourceClass::from_name(class)
                .ok_or_else(|| format!("unknown source class {class:?}"))?;
            let slot_seconds = slot
                .parse::<u64>()
                .ok()
                .filter(|s| *s > 0)
                .ok_or_else(|| format!("hooked leg {leg:?}: bad slot seconds"))?;
            Ok(HookedLeg {
                class,
                host: host.to_string(),
                slot_seconds,
            })
        })
        .collect()
}

/// `nudge` arguments: --class, --host, --stream, optional --hint, --at.
fn parse_nudge(args: &[String]) -> Result<Nudge, String> {
    let mut rest = Vec::new();
    let (mut stream, mut hint, mut at) = (None, String::new(), None);
    let mut i = 0;
    while i < args.len() {
        let value = || {
            args.get(i + 1)
                .cloned()
                .ok_or_else(|| format!("{} needs a value", args[i]))
        };
        match args[i].as_str() {
            "--stream" => stream = Some(value()?),
            "--hint" => hint = value()?,
            "--at" => {
                at = Some(
                    value()?
                        .parse::<u64>()
                        .map_err(|_| "--at needs unix seconds".to_string())?,
                )
            }
            _ => {
                rest.push(args[i].clone());
                rest.extend(args.get(i + 1).cloned());
            }
        }
        i += 2;
    }
    let (class, host) = class_and_host(&rest)?;
    let stream = stream.ok_or("missing --stream")?;
    Ok(Nudge::new(
        class,
        &host,
        &stream,
        &hint,
        at.unwrap_or_else(now_unix),
    ))
}

fn class_and_host(args: &[String]) -> Result<(SourceClass, String), String> {
    let mut class = None;
    let mut host = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--class" => {
                class = args.get(i + 1).cloned();
                i += 2;
            }
            "--host" => {
                host = args.get(i + 1).cloned();
                i += 2;
            }
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    let class = class.ok_or("missing --class")?;
    let class =
        SourceClass::from_name(&class).ok_or_else(|| format!("unknown source class {class:?}"))?;
    let host = host.ok_or("missing --host")?;
    Ok((class, host))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!(
            "atlas-sweep {}",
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
    let Some(state_dir) = state_dir else {
        return usage_fail("missing --state-dir DIR");
    };
    let Some((action, action_args)) = rest.split_first() else {
        return usage_fail(
            "missing action (pause-class|resume-class|run-once|dead-letter|report|nudge|nudges|opencode)",
        );
    };
    let result = match action.as_str() {
        "pause-class" | "resume-class" => class_and_host(action_args)
            .map_err(|e| format!("usage: {e}"))
            .and_then(|(class, host)| {
                let f = if action == "pause-class" {
                    pause_class
                } else {
                    resume_class
                };
                f(&state_dir, class, &host)
                    .map(|()| {
                        format!(
                            "{} {}",
                            action,
                            atlas_core::sweep::class_host_key(class, &host)
                        )
                    })
                    .map_err(|e| e.to_string())
            }),
        "run-once" => {
            let Some(path) = action_args.first() else {
                return usage_fail("run-once needs a REQUEST.json path");
            };
            let text = match std::fs::read_to_string(path) {
                Ok(text) => text,
                Err(e) => return fail(&format!("read {path}: {e}")),
            };
            let req: RunRequest = match serde_json::from_str(&text) {
                Ok(req) => req,
                Err(e) => return fail(&format!("parse {path}: {e}")),
            };
            match run_once(&state_dir, &req) {
                Ok(outcome) => {
                    if outcome.status == atlas_core::sweep::RunStatus::OverlapSkip {
                        println!("overlap-skip");
                        return ExitCode::SUCCESS;
                    }
                    let doc = serde_json::json!({
                        "status": format!("{:?}", outcome.status),
                        "records": outcome.records,
                        "report": outcome.report,
                        "alerts": outcome.alerts,
                    });
                    println!("{doc}");
                    Ok(String::new())
                }
                Err(e) => Err(e.to_string()),
            }
            .map(|_| String::new())
        }
        "dead-letter" => match action_args.first().map(String::as_str) {
            Some("list") => dead_letter_list(&state_dir)
                .map(|refs| refs.join("\n"))
                .map_err(|e| e.to_string()),
            Some("retry") => action_args
                .get(1)
                .ok_or_else(|| "usage: dead-letter retry needs a REF".to_string())
                .and_then(|r| dead_letter_retry(&state_dir, r).map_err(|e| e.to_string()))
                .map(|()| String::new()),
            Some("drop") => action_args
                .get(1)
                .ok_or_else(|| "usage: dead-letter drop needs a REF".to_string())
                .and_then(|r| dead_letter_drop(&state_dir, r).map_err(|e| e.to_string()))
                .map(|()| String::new()),
            _ => Err("usage: dead-letter needs list|retry REF|drop REF".to_string()),
        },
        "report" => {
            let rows = match cycle_report(&state_dir) {
                Ok(rows) => rows,
                Err(e) => return fail(&e.to_string()),
            };
            if let Some(pos) = action_args.iter().position(|a| a == "--hooked") {
                let legs = match action_args
                    .get(pos + 1)
                    .ok_or_else(|| "report --hooked needs CLASS@HOST:SLOT_SECONDS".to_string())
                    .and_then(|spec| parse_hooked(spec))
                {
                    Ok(legs) => legs,
                    Err(e) => return usage_fail(&e),
                };
                let silent = match hook_silent_legs(&state_dir, &legs, now_unix()) {
                    Ok(silent) => silent,
                    Err(e) => return fail(&e.to_string()),
                };
                println!(
                    "{}",
                    serde_json::json!({"rows": rows, "hook_silent": silent})
                );
            } else if let Some(pos) = action_args.iter().position(|a| a == "--run") {
                let Some(run_id) = action_args.get(pos + 1) else {
                    return usage_fail("report --run needs a RUN_ID");
                };
                match rows.iter().find(|row| &row.run_id == run_id) {
                    Some(row) => println!("{}", serde_json::json!(row)),
                    None => return fail(&format!("no report row for run {run_id}")),
                }
            } else {
                println!("{}", serde_json::json!(rows));
            }
            Ok(String::new())
        }
        "nudge" => parse_nudge(action_args)
            .map_err(|e| format!("usage: {e}"))
            .and_then(|nudge| {
                write_nudge(&state_dir, &nudge)
                    .map(|_| format!("nudged {}", nudge.key()))
                    .map_err(|e| e.to_string())
            }),
        "nudges" => pending_nudges(&state_dir)
            .map(|(spooled, malformed)| {
                let nudges: Vec<_> = spooled.into_iter().map(|s| s.nudge).collect();
                serde_json::json!({"nudges": nudges, "malformed": malformed.len()}).to_string()
            })
            .map_err(|e| e.to_string()),
        "opencode" => opencode(&state_dir, action_args),
        other => Err(format!("usage: unknown action {other:?}")),
    };
    match result {
        Ok(text) => {
            if !text.is_empty() {
                println!("{text}");
            }
            ExitCode::SUCCESS
        }
        Err(msg) => match msg.strip_prefix("usage: ") {
            Some(msg) => usage_fail(msg),
            None => fail(&msg),
        },
    }
}

/// Flags of the `opencode` action.
#[derive(Default)]
struct OpencodeArgs {
    db: Option<PathBuf>,
    stage_db: Option<PathBuf>,
    unit: Option<String>,
    host: Option<String>,
    start_ms: Option<i64>,
    dry_run: bool,
}

fn parse_opencode_args(args: &[String]) -> Result<OpencodeArgs, String> {
    let mut out = OpencodeArgs::default();
    let mut i = 0;
    while i < args.len() {
        let value = |i: usize| {
            args.get(i + 1)
                .cloned()
                .ok_or_else(|| format!("usage: {} needs a value", args[i]))
        };
        match args[i].as_str() {
            "--db" => out.db = Some(PathBuf::from(value(i)?)),
            "--stage-db" => out.stage_db = Some(PathBuf::from(value(i)?)),
            "--unit" => out.unit = Some(value(i)?),
            "--host" => out.host = Some(value(i)?),
            "--start-ms" => {
                out.start_ms = Some(
                    value(i)?
                        .parse()
                        .map_err(|e| format!("usage: --start-ms: {e}"))?,
                );
            }
            "--dry-run" => {
                out.dry_run = true;
                i += 1;
                continue;
            }
            other => return Err(format!("usage: opencode: unknown flag {other:?}")),
        }
        i += 2;
    }
    Ok(out)
}

/// The OpenCode leg (#18763). Prints one JSON document.
fn opencode(state_dir: &std::path::Path, args: &[String]) -> Result<String, String> {
    let args = parse_opencode_args(args)?;
    let db = args.db.ok_or("usage: opencode needs --db OPENCODE_DB")?;
    let host = args.host.ok_or("usage: opencode needs --host HOST")?;
    let mut cursor = load_cursor(state_dir).map_err(|e| e.to_string())?;
    let has_cursor = state_dir
        .join(atlas_core::opencode_sweep::CURSOR_FILE)
        .exists();
    if let Some(start) = args.start_ms {
        if has_cursor {
            return Err(
                "usage: --start-ms only seeds a new cursor; this state dir already has one"
                    .to_string(),
            );
        }
        cursor = OpencodeCursor {
            after_ms: Some(start),
            ..OpencodeCursor::default()
        };
    } else if !has_cursor && !args.dry_run {
        return Err(
            "usage: the first opencode run needs --start-ms MS; a pass over the whole \
             store is a backfill, which needs approval (#6019 section 6)"
                .to_string(),
        );
    }

    if args.dry_run {
        if args.start_ms.is_some() {
            // Preview from the proposed start without saving it: use a
            // scratch copy of the state dir's view.
            let lines = atlas_core::opencode_sweep::discover_opencode_sessions(
                &db,
                &cursor,
                classify_by_secret_patterns,
            )
            .map_err(|e| e.to_string())?;
            let doc = serde_json::json!({
                "dry_run": true,
                "cursor": cursor,
                "candidates": lines.candidates.iter().map(|c| serde_json::json!({
                    "source_ref": c.facts.source_ref,
                    "terminal": c.facts.terminal,
                    "secret_tier": c.facts.secret_tier,
                    "bytes": c.facts.bytes,
                })).collect::<Vec<_>>(),
                "gone": lines.gone,
            });
            return Ok(doc.to_string());
        }
        let lines = dry_run_opencode_sweep(state_dir, &db, classify_by_secret_patterns)
            .map_err(|e| e.to_string())?;
        let doc = serde_json::json!({"dry_run": true, "cursor": cursor, "decisions": lines});
        return Ok(doc.to_string());
    }

    let stage_db = args
        .stage_db
        .ok_or("usage: opencode needs --stage-db STAGE_DB (or --dry-run)")?;
    let unit = args
        .unit
        .ok_or("usage: opencode needs --unit UNIT (or --dry-run)")?;
    let now_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| format!("clock: {e}"))?
        .as_secs();
    let parent = |p: &std::path::Path| {
        p.parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .map_or_else(|| PathBuf::from("."), std::path::Path::to_path_buf)
    };
    let measurements = atlas_core::sweep_probe::HostProbe::begin(&parent(&db), &parent(&stage_db))
        .and_then(|probe| probe.finish(0, 0, 0))
        .map_err(|e| e.to_string())?;
    if args.start_ms.is_some() {
        save_cursor(state_dir, &cursor).map_err(|e| e.to_string())?;
    }
    let mut conn = rusqlite::Connection::open(&stage_db)
        .map_err(|e| format!("open {}: {e}", stage_db.display()))?;
    let spec = OpencodeRunSpec {
        run_id: format!("opencode-{now_unix}"),
        batch_id: format!("opencode-{now_unix}"),
        host,
        at: atlas_core::classify::iso_now(now_unix),
        now_unix,
        measurements,
        envelope: Vec::new(),
    };
    let result = run_opencode_sweep(
        state_dir,
        &db,
        &mut conn,
        &unit,
        &spec,
        classify_by_secret_patterns,
    )
    .map_err(|e| e.to_string())?;
    if result.outcome.status == atlas_core::sweep::RunStatus::OverlapSkip {
        return Ok("overlap-skip".to_string());
    }
    let doc = serde_json::json!({
        "status": format!("{:?}", result.outcome.status),
        "records": result.outcome.records,
        "report": result.outcome.report,
        "alerts": result.outcome.alerts,
        "cursor_before": result.cursor_before,
        "cursor_after": result.cursor_after,
        "gone": result.gone,
    });
    Ok(doc.to_string())
}
