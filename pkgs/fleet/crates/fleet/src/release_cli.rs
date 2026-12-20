//! Root built-in CLI handlers for `fleet version` (v2 sub-args),
//! `fleet pre-release`, `fleet release` (incl. `attempt`, `records`, `audit`),
//! and `fleet build` (Option A — no `fleet-registry/src/lib.rs` collision).
//!
//! Strict argument contract (#3352): every verb parses its entire command line
//! before any subprocess, network, or file write. Unknown flags, valueless
//! options, and stray positionals return exit 2 naming the offending token.
//!
//! Exit codes:
//! - 0: success or idempotent noop
//! - 2: usage error
//! - 3: refused (fail-closed, nothing minted) or audit disagreements / dirty build
//! - 4: retryable (CAS push exhausted)
//! - 5: backend / GitHub sync error (check `tags_landed` in JSON)

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::Command;

use fleet_release::{
    AttemptRequest, ChangeClass, ClassEvidence, Clock, DEFAULT_LEDGER_REF, DeployKind,
    DeriveBranch, Digest, Engine, EngineConfig, EngineError, Enrollment, Evidence, GhCli, GitCli,
    RefKind, ReleaseRequest, ReleaseResult, Sha, Slug, Stage, SystemClock, TagState, TagStore,
    UnitName, UnitRequest, default_grandfathered, derive_version,
};
use serde_json::{Value, json};

pub const EXIT_OK: i32 = 0;
pub const EXIT_USAGE: i32 = 2;
pub const EXIT_REFUSED: i32 = 3;
pub const EXIT_RETRYABLE: i32 = 4;
pub const EXIT_BACKEND: i32 = 5;

const RELEASE_USAGE: &str = "\
usage: fleet release [attempt|records|audit] [options]

Options:
  --unit <id[,id...]>         Target unit(s) (repeatable; must match evidence)
  --sha <40-hex>              Immutable commit SHA
  --artifact <sha256:hex>     Artifact digest (single-unit cross-check)
  --evidence <file|->         fleet-release-evidence/v1 or evidence-set JSON
  --input-hash <sha256:hex>   Optional M1 input_hash override (single-unit)
  --from <repo/v...-dev.N+..> Promote existing repo prerelease tag (R-PRE-7)
  --ref <branch>              Source ref (default: main)
  --kind <kind>               Declared kind: full|standard|hotfix|unit-release
  --class <c|unit=c>          Change class: feature|fix (repeatable)
  --repo-unit-tags            Include repo+unit tags (default on)
  --include-unchanged         Mint even if input_hash matches last clean tag
  --no-latest                 Do not mark GitHub Release as latest
  --no-github                 Skip GitHub Release convergence
  --env <env>                 Destination environment metadata
  --channel <channel>         Destination channel metadata
  --dry-run                   Plan and validate without pushing tags/ledger
  --format <text|json>        Output format (default: text)
  --repo <owner/name>         GitHub repository slug (optional)
  --repo-dir <dir>            Git repository path (default: .)
  --remote <name>             Git remote name (default: origin)
  --ledger-ref <ref>          Ledger ref (default: refs/fleet/ledger)
  --enrollment <path>         Unit registry JSON (default: deploy/units.json)
  --max-attempts <n>          Max CAS retry attempts (default: 8)
  --out <file>                Write JSON output to file (records)
  --source <auto|ledger|tags> Record source (records)
  --rebuild-state             Rebuild ledger state cache from tags+log (audit)
  --outcome <failed|skipped>  Attempt outcome (attempt)
  --batch <id>                Batch identifier (attempt)
  --reason <text>             Failure/skip reason (attempt)
  -h, --help                  Show this help";

const PRERELEASE_USAGE: &str = "\
usage: fleet pre-release [options]

Mints -dev.N+meta prerelease tags only (spec §7.2); never mints clean tags
and never marks a GitHub Release as latest.

Accepts the same flags as `fleet release` (except --from and --no-latest).
Use --actor <slug> to override the actor metadata field.";

const VERSION_V2_USAGE: &str = "\
usage: fleet version [--unit <id>] [--next [--class feature|fix]] [--derive] [--lines] [--format text|json] [--repo-dir <dir>] [--remote <name>] [--ledger-ref <ref>]

With no arguments, prints the legacy version, build, derived version,
source revision, and enabled capabilities.";

const BUILD_USAGE: &str = "\
usage: fleet build --unit <id> [--commit|--dirty] [--repo-dir <dir>] [--format text|json]

Computes the derived local build version (R-PRE-5). Never compiles locally.
Exits 3 if the working tree is dirty unless --commit or --dirty is passed.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutputFormat {
    Text,
    Json,
}

#[derive(Debug, Clone)]
struct CommonOpts {
    format: OutputFormat,
    repo_dir: PathBuf,
    remote: String,
    gh_repo: Option<String>,
    ledger_ref: String,
    enrollment: PathBuf,
    max_attempts: u32,
    dry_run: bool,
}

impl Default for CommonOpts {
    fn default() -> Self {
        Self {
            format: OutputFormat::Text,
            repo_dir: PathBuf::from("."),
            remote: "origin".to_string(),
            gh_repo: None,
            ledger_ref: DEFAULT_LEDGER_REF.to_string(),
            enrollment: PathBuf::from("deploy/units.json"),
            max_attempts: 8,
            dry_run: false,
        }
    }
}

/// Entry point for `fleet release ...`.
pub fn run_release(args: &[String]) -> i32 {
    if args.len() == 1 && is_help(&args[0]) {
        println!("{RELEASE_USAGE}");
        return EXIT_OK;
    }
    match args.first().map(String::as_str) {
        Some("records") => run_records(&args[1..]),
        Some("audit") => run_audit(&args[1..]),
        Some("attempt") => run_attempt(&args[1..]),
        _ => run_release_or_pre(args, false),
    }
}

/// Entry point for `fleet pre-release ...`.
pub fn run_prerelease(args: &[String]) -> i32 {
    if args.len() == 1 && is_help(&args[0]) {
        println!("{PRERELEASE_USAGE}");
        return EXIT_OK;
    }
    run_release_or_pre(args, true)
}

/// Entry point for `fleet version <sub-args...>` (no-arg path stays in `main.rs`).
pub fn run_version_v2(args: &[String]) -> i32 {
    if args.len() == 1 && is_help(&args[0]) {
        println!("{VERSION_V2_USAGE}");
        return EXIT_OK;
    }
    let mut unit_opt: Option<String> = None;
    let mut want_next = false;
    let mut class_opt: Option<ChangeClass> = None;
    let mut want_derive = false;
    let mut want_lines = false;
    let mut common = CommonOpts::default();

    let mut i = 0;
    while i < args.len() {
        let (flag, val_opt, step) = split_flag(args, i);
        match flag {
            "-h" | "--help" => {
                if val_opt.is_some() {
                    return usage_err("--help does not take a value");
                }
                return usage_err("unexpected argument alongside '--help' for 'fleet version'");
            }
            "--unit" => match take_value("--unit", val_opt, args, i) {
                Ok((v, s)) => {
                    unit_opt = Some(v.to_string());
                    i += s;
                }
                Err(code) => return code,
            },
            "--next" => {
                if val_opt.is_some() {
                    return usage_err("--next does not take a value");
                }
                want_next = true;
                i += step;
            }
            "--derive" => {
                if val_opt.is_some() {
                    return usage_err("--derive does not take a value");
                }
                want_derive = true;
                i += step;
            }
            "--lines" => {
                if val_opt.is_some() {
                    return usage_err("--lines does not take a value");
                }
                want_lines = true;
                i += step;
            }
            "--class" => match take_value("--class", val_opt, args, i) {
                Ok((v, s)) => match ChangeClass::parse(v) {
                    Some(c) => {
                        class_opt = Some(c);
                        i += s;
                    }
                    None => {
                        return usage_err(&format!("invalid --class '{v}' (expected feature|fix)"));
                    }
                },
                Err(code) => return code,
            },
            "--format" => match parse_format_flag(val_opt, args, i, &mut common.format) {
                Ok(s) => i += s,
                Err(code) => return code,
            },
            "--repo-dir" => match take_value("--repo-dir", val_opt, args, i) {
                Ok((v, s)) => {
                    common.repo_dir = PathBuf::from(v);
                    i += s;
                }
                Err(code) => return code,
            },
            "--remote" => match take_value("--remote", val_opt, args, i) {
                Ok((v, s)) => {
                    common.remote = v.to_string();
                    i += s;
                }
                Err(code) => return code,
            },
            "--ledger-ref" => match take_value("--ledger-ref", val_opt, args, i) {
                Ok((v, s)) => {
                    common.ledger_ref = v.to_string();
                    i += s;
                }
                Err(code) => return code,
            },
            other => {
                return usage_err(&format!(
                    "unexpected argument '{other}' for 'fleet version'"
                ));
            }
        }
    }

    if class_opt.is_some() && !want_next {
        return usage_err("--class requires --next");
    }

    let unit_name = match unit_opt.as_deref() {
        Some(u) => match UnitName::new(u) {
            Ok(n) => Some(n),
            Err(e) => return usage_err(&format!("invalid --unit '{u}': {e}")),
        },
        None => None,
    };

    let known = unit_name.iter().cloned().collect::<BTreeSet<_>>();
    let git = GitCli::new(
        common.repo_dir.clone(),
        common.remote.clone(),
        known.clone(),
    );
    let snap = match git.snapshot(&common.ledger_ref) {
        Ok(s) => s,
        Err(e) => return backend_err(common.format, &e.to_string(), false),
    };
    let grand = default_grandfathered();
    let (ts, _) = TagState::build(&snap, &known, &grand);

    if want_lines {
        let mut lines = serde_json::Map::new();
        for (u, core, tagged) in ts.all_last_clean() {
            lines.insert(
                u.to_string(),
                json!({
                    "last_clean": core.bare_string(),
                    "tag": format!("{u}/v{core}"),
                    "sha": tagged.commit.to_string(),
                }),
            );
        }
        if common.format == OutputFormat::Json {
            println!("{}", Value::Object(lines));
        } else {
            for (u, v) in lines {
                println!("{u}: {}", v["tag"].as_str().unwrap_or(""));
            }
        }
        return EXIT_OK;
    }

    let target = unit_name.unwrap_or_else(|| UnitName::new("fleet").expect("fleet"));
    let last_clean = ts
        .last_clean(&target)
        .map(|(c, t)| (c, t.commit.to_string()));
    let next_fix = fleet_release::next_version(
        last_clean.as_ref().map(|(c, _)| *c),
        ChangeClass::Fix,
        &target,
    )
    .ok()
    .map(|c| c.bare_string());
    let next_feature = fleet_release::next_version(
        last_clean.as_ref().map(|(c, _)| *c),
        ChangeClass::Feature,
        &target,
    )
    .ok()
    .map(|c| c.bare_string());
    let derived = if want_derive {
        let short = git_short_head(&common.repo_dir);
        Some(derive_version(
            last_clean.as_ref().map(|(c, _)| *c),
            0,
            short.as_deref(),
            &DeriveBranch::Main,
            git_is_dirty(&common.repo_dir).unwrap_or(false),
        ))
    } else {
        None
    };

    if common.format == OutputFormat::Json {
        println!(
            "{}",
            json!({
                "unit": target.to_string(),
                "last_clean": last_clean.as_ref().map(|(c, _)| c.bare_string()),
                "last_clean_sha": last_clean.as_ref().map(|(_, s)| s.clone()),
                "next_fix": next_fix,
                "next_feature": next_feature,
                "derived": derived,
            })
        );
    } else if want_next {
        let chosen = match class_opt.unwrap_or(ChangeClass::Fix) {
            ChangeClass::Fix => next_fix,
            ChangeClass::Feature => next_feature,
        };
        println!("{}", chosen.unwrap_or_default());
    } else if let Some(d) = derived {
        println!("{d}");
    } else {
        println!(
            "{}: {}",
            target,
            last_clean
                .as_ref()
                .map(|(c, _)| c.bare_string())
                .unwrap_or_else(|| "none".to_string())
        );
    }
    EXIT_OK
}

/// Entry point for `fleet build ...` (version stamping + dirty gate; never compiles locally).
pub fn run_build(args: &[String]) -> i32 {
    if args.is_empty() || (args.len() == 1 && is_help(&args[0])) {
        println!("{BUILD_USAGE}");
        return if args.is_empty() { EXIT_USAGE } else { EXIT_OK };
    }
    let mut unit_opt: Option<String> = None;
    let mut allow_dirty = false;
    let mut require_commit = false;
    let mut repo_dir = PathBuf::from(".");
    let mut format = OutputFormat::Text;

    let mut i = 0;
    while i < args.len() {
        let (flag, val_opt, step) = split_flag(args, i);
        match flag {
            "-h" | "--help" => {
                println!("{BUILD_USAGE}");
                return EXIT_OK;
            }
            "--unit" => match take_value("--unit", val_opt, args, i) {
                Ok((v, s)) => {
                    unit_opt = Some(v.to_string());
                    i += s;
                }
                Err(code) => return code,
            },
            "--commit" => {
                if val_opt.is_some() {
                    return usage_err("--commit does not take a value");
                }
                require_commit = true;
                i += step;
            }
            "--dirty" => {
                if val_opt.is_some() {
                    return usage_err("--dirty does not take a value");
                }
                allow_dirty = true;
                i += step;
            }
            "--repo-dir" => match take_value("--repo-dir", val_opt, args, i) {
                Ok((v, s)) => {
                    repo_dir = PathBuf::from(v);
                    i += s;
                }
                Err(code) => return code,
            },
            "--format" => match parse_format_flag(val_opt, args, i, &mut format) {
                Ok(s) => i += s,
                Err(code) => return code,
            },
            other => return usage_err(&format!("unexpected argument '{other}' for 'fleet build'")),
        }
    }

    if allow_dirty && require_commit {
        return usage_err("--commit and --dirty are mutually exclusive");
    }
    let Some(unit_raw) = unit_opt else {
        return usage_err("fleet build requires --unit <id>");
    };
    let unit = match UnitName::new(&unit_raw) {
        Ok(u) => u,
        Err(e) => return usage_err(&format!("invalid --unit '{unit_raw}': {e}")),
    };

    let dirty = git_is_dirty(&repo_dir).unwrap_or(false);
    if dirty && !allow_dirty && !require_commit {
        return refusal_err(
            format,
            "dirty-tree",
            "working tree is dirty; pass --dirty or --commit (R-PRE-5)",
        );
    }
    let short = git_short_head(&repo_dir);
    let version = derive_version(
        None,
        0,
        short.as_deref(),
        &DeriveBranch::Main,
        dirty && allow_dirty,
    );
    if format == OutputFormat::Json {
        println!(
            "{}",
            json!({
                "unit": unit.to_string(),
                "version": version,
                "sha": short,
                "dirty": dirty && allow_dirty,
                "note": "local build version stamp only; remote compilation runs via fleet queue dispatch",
            })
        );
    } else {
        println!("{version}");
    }
    EXIT_OK
}

fn run_records(args: &[String]) -> i32 {
    let mut common = CommonOpts::default();
    let mut unit_filter: Option<BTreeSet<UnitName>> = None;
    let mut out_path: Option<PathBuf> = None;
    let mut source = "auto".to_string();

    let mut i = 0;
    while i < args.len() {
        let (flag, val_opt, _step) = split_flag(args, i);
        match flag {
            "-h" | "--help" => {
                println!("{RELEASE_USAGE}");
                return EXIT_OK;
            }
            "--unit" => match take_value("--unit", val_opt, args, i) {
                Ok((v, s)) => {
                    let set = unit_filter.get_or_insert_with(BTreeSet::new);
                    for part in v.split(',') {
                        match UnitName::new(part.trim()) {
                            Ok(u) => {
                                set.insert(u);
                            }
                            Err(e) => return usage_err(&format!("invalid --unit '{part}': {e}")),
                        }
                    }
                    i += s;
                }
                Err(code) => return code,
            },
            "--source" => match take_value("--source", val_opt, args, i) {
                Ok((v, s)) if matches!(v, "auto" | "ledger" | "tags") => {
                    source = v.to_string();
                    i += s;
                }
                Ok((v, _)) => {
                    return usage_err(&format!(
                        "invalid --source '{v}' (expected auto|ledger|tags)"
                    ));
                }
                Err(code) => return code,
            },
            "--out" => match take_value("--out", val_opt, args, i) {
                Ok((v, s)) => {
                    out_path = Some(PathBuf::from(v));
                    i += s;
                }
                Err(code) => return code,
            },
            "--format" => match parse_format_flag(val_opt, args, i, &mut common.format) {
                Ok(s) => i += s,
                Err(code) => return code,
            },
            "--repo-dir" | "--remote" | "--ledger-ref" | "--repo" => {
                match parse_common_value(flag, val_opt, args, i, &mut common) {
                    Ok(s) => i += s,
                    Err(code) => return code,
                }
            }
            other => {
                return usage_err(&format!(
                    "unexpected argument '{other}' for 'fleet release records'"
                ));
            }
        }
    }
    let _ = source;
    let known = unit_filter.clone().unwrap_or_default();
    let git = GitCli::new(common.repo_dir, common.remote, known);
    let gh = GhCli::new(common.gh_repo.unwrap_or_default());
    let clock = SystemClock;
    let grand = default_grandfathered();
    let engine = Engine {
        git: &git,
        gh: &gh,
        clock: &clock,
        cfg: EngineConfig {
            ledger_ref: common.ledger_ref,
            ..EngineConfig::default()
        },
        grandfathered: &grand,
    };
    match engine.records(unit_filter.as_ref()) {
        Ok(records) => {
            let rendered = serde_json::to_string_pretty(&records).unwrap_or_default();
            if let Some(path) = out_path {
                if let Err(e) = fs::write(&path, format!("{rendered}\n")) {
                    return backend_err(
                        common.format,
                        &format!("write {}: {e}", path.display()),
                        false,
                    );
                }
            } else {
                println!("{rendered}");
            }
            EXIT_OK
        }
        Err(e) => map_engine_error(common.format, e),
    }
}

fn run_audit(args: &[String]) -> i32 {
    let mut common = CommonOpts::default();
    let mut rebuild_state = false;
    let mut i = 0;
    while i < args.len() {
        let (flag, val_opt, step) = split_flag(args, i);
        match flag {
            "-h" | "--help" => {
                println!("{RELEASE_USAGE}");
                return EXIT_OK;
            }
            "--rebuild-state" => {
                if val_opt.is_some() {
                    return usage_err("--rebuild-state does not take a value");
                }
                rebuild_state = true;
                i += step;
            }
            "--format" => match parse_format_flag(val_opt, args, i, &mut common.format) {
                Ok(s) => i += s,
                Err(code) => return code,
            },
            "--repo-dir" | "--remote" | "--ledger-ref" | "--repo" => {
                match parse_common_value(flag, val_opt, args, i, &mut common) {
                    Ok(s) => i += s,
                    Err(code) => return code,
                }
            }
            other => {
                return usage_err(&format!(
                    "unexpected argument '{other}' for 'fleet release audit'"
                ));
            }
        }
    }
    let known = BTreeSet::new();
    let git = GitCli::new(common.repo_dir, common.remote, known.clone());
    let gh = GhCli::new(common.gh_repo.unwrap_or_default());
    let clock = SystemClock;
    let grand = default_grandfathered();
    let engine = Engine {
        git: &git,
        gh: &gh,
        clock: &clock,
        cfg: EngineConfig {
            ledger_ref: common.ledger_ref,
            ..EngineConfig::default()
        },
        grandfathered: &grand,
    };
    if rebuild_state {
        if let Err(e) = engine.rebuild_ledger_state(&known) {
            return map_engine_error(common.format, e);
        }
    }
    match engine.audit(&known) {
        Ok(report) => {
            if common.format == OutputFormat::Json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).unwrap_or_default()
                );
            } else {
                println!(
                    "audit: ok={} tags={} ledger_tags={} disagreements={}",
                    report.ok,
                    report.tag_count,
                    report.ledger_tag_count,
                    report.disagreements.len()
                );
            }
            if report.ok { EXIT_OK } else { EXIT_REFUSED }
        }
        Err(e) => map_engine_error(common.format, e),
    }
}

fn run_attempt(args: &[String]) -> i32 {
    let mut common = CommonOpts::default();
    let mut units: Vec<UnitName> = Vec::new();
    let mut sha_opt: Option<Sha> = None;
    let mut outcome_opt: Option<String> = None;
    let mut batch: Option<String> = None;
    let mut reason: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        let (flag, val_opt, _) = split_flag(args, i);
        match flag {
            "-h" | "--help" => {
                println!("{RELEASE_USAGE}");
                return EXIT_OK;
            }
            "--unit" => match take_value("--unit", val_opt, args, i) {
                Ok((v, s)) => {
                    for part in v.split(',') {
                        match UnitName::new(part.trim()) {
                            Ok(u) => units.push(u),
                            Err(e) => return usage_err(&format!("invalid --unit '{part}': {e}")),
                        }
                    }
                    i += s;
                }
                Err(code) => return code,
            },
            "--sha" => match take_value("--sha", val_opt, args, i) {
                Ok((v, s)) => match Sha::full(v) {
                    Ok(sha) => {
                        sha_opt = Some(sha);
                        i += s;
                    }
                    Err(e) => return usage_err(&format!("invalid --sha '{v}': {e}")),
                },
                Err(code) => return code,
            },
            "--outcome" => match take_value("--outcome", val_opt, args, i) {
                Ok((v, s)) if matches!(v, "failed" | "skipped") => {
                    outcome_opt = Some(v.to_string());
                    i += s;
                }
                Ok((v, _)) => {
                    return usage_err(&format!(
                        "invalid --outcome '{v}' (expected failed|skipped)"
                    ));
                }
                Err(code) => return code,
            },
            "--batch" => match take_value("--batch", val_opt, args, i) {
                Ok((v, s)) => {
                    batch = Some(v.to_string());
                    i += s;
                }
                Err(code) => return code,
            },
            "--reason" => match take_value("--reason", val_opt, args, i) {
                Ok((v, s)) => {
                    reason = Some(v.to_string());
                    i += s;
                }
                Err(code) => return code,
            },
            "--format" => match parse_format_flag(val_opt, args, i, &mut common.format) {
                Ok(s) => i += s,
                Err(code) => return code,
            },
            "--repo-dir" | "--remote" | "--ledger-ref" | "--repo" | "--max-attempts" => {
                match parse_common_value(flag, val_opt, args, i, &mut common) {
                    Ok(s) => i += s,
                    Err(code) => return code,
                }
            }
            other => {
                return usage_err(&format!(
                    "unexpected argument '{other}' for 'fleet release attempt'"
                ));
            }
        }
    }

    if units.is_empty() {
        return usage_err("fleet release attempt requires --unit <id>");
    }
    let Some(sha) = sha_opt else {
        return usage_err("fleet release attempt requires --sha <40-hex>");
    };
    let Some(outcome) = outcome_opt else {
        return usage_err("fleet release attempt requires --outcome failed|skipped");
    };

    let known: BTreeSet<_> = units.iter().cloned().collect();
    let git = GitCli::new(common.repo_dir, common.remote, known);
    let gh = GhCli::new(common.gh_repo.unwrap_or_default());
    let clock = SystemClock;
    let grand = default_grandfathered();
    let engine = Engine {
        git: &git,
        gh: &gh,
        clock: &clock,
        cfg: EngineConfig {
            ledger_ref: common.ledger_ref,
            max_attempts: common.max_attempts,
            ..EngineConfig::default()
        },
        grandfathered: &grand,
    };

    let mut tip = None;
    for u in units {
        match engine.record_attempt(&AttemptRequest {
            unit: u,
            sha: sha.clone(),
            outcome: outcome.clone(),
            batch: batch.clone(),
            reason: reason.clone(),
        }) {
            Ok(t) => tip = t,
            Err(e) => return map_engine_error(common.format, e),
        }
    }
    if common.format == OutputFormat::Json {
        println!("{}", json!({ "ok": true, "ledger_tip": tip }));
    } else {
        println!("recorded attempt outcome={outcome} sha={sha}");
    }
    EXIT_OK
}

fn run_release_or_pre(args: &[String], prerelease_only: bool) -> i32 {
    let verb = if prerelease_only {
        "pre-release"
    } else {
        "release"
    };
    let mut common = CommonOpts::default();
    let mut units: Vec<UnitName> = Vec::new();
    let mut sha_opt: Option<Sha> = None;
    let mut artifact_opt: Option<Digest> = None;
    let mut input_hash_opt: Option<Digest> = None;
    let mut evidence_path: Option<String> = None;
    let mut from_tag: Option<String> = None;
    let mut ref_name = "main".to_string();
    let mut declared_kind: Option<DeployKind> = None;
    let mut global_class: Option<ChangeClass> = None;
    let mut unit_classes: BTreeMap<UnitName, ChangeClass> = BTreeMap::new();
    let mut include_unchanged = false;
    let mut no_latest = false;
    let mut no_github = false;
    let mut actor_raw =
        std::env::var("GITHUB_ACTOR").unwrap_or_else(|_| "fleet-release-bot".to_string());

    let mut i = 0;
    while i < args.len() {
        let (flag, val_opt, step) = split_flag(args, i);
        match flag {
            "-h" | "--help" => {
                println!(
                    "{}",
                    if prerelease_only {
                        PRERELEASE_USAGE
                    } else {
                        RELEASE_USAGE
                    }
                );
                return EXIT_OK;
            }
            "--unit" => match take_value("--unit", val_opt, args, i) {
                Ok((v, s)) => {
                    for part in v.split(',') {
                        match UnitName::new(part.trim()) {
                            Ok(u) => units.push(u),
                            Err(e) => return usage_err(&format!("invalid --unit '{part}': {e}")),
                        }
                    }
                    i += s;
                }
                Err(code) => return code,
            },
            "--sha" => match take_value("--sha", val_opt, args, i) {
                Ok((v, s)) => match Sha::full(v) {
                    Ok(sha) => {
                        sha_opt = Some(sha);
                        i += s;
                    }
                    Err(e) => return usage_err(&format!("invalid --sha '{v}': {e}")),
                },
                Err(code) => return code,
            },
            "--artifact" => match take_value("--artifact", val_opt, args, i) {
                Ok((v, s)) => match Digest::parse(v) {
                    Ok(d) => {
                        artifact_opt = Some(d);
                        i += s;
                    }
                    Err(e) => return usage_err(&format!("invalid --artifact '{v}': {e}")),
                },
                Err(code) => return code,
            },
            "--input-hash" => match take_value("--input-hash", val_opt, args, i) {
                Ok((v, s)) => match Digest::parse(v) {
                    Ok(d) => {
                        input_hash_opt = Some(d);
                        i += s;
                    }
                    Err(e) => return usage_err(&format!("invalid --input-hash '{v}': {e}")),
                },
                Err(code) => return code,
            },
            "--evidence" => match take_value("--evidence", val_opt, args, i) {
                Ok((v, s)) => {
                    evidence_path = Some(v.to_string());
                    i += s;
                }
                Err(code) => return code,
            },
            "--from" if !prerelease_only => match take_value("--from", val_opt, args, i) {
                Ok((v, s)) => {
                    from_tag = Some(v.to_string());
                    i += s;
                }
                Err(code) => return code,
            },
            "--ref" => match take_value("--ref", val_opt, args, i) {
                Ok((v, s)) => {
                    ref_name = v.to_string();
                    i += s;
                }
                Err(code) => return code,
            },
            "--kind" => match take_value("--kind", val_opt, args, i) {
                Ok((v, s)) => match DeployKind::parse(v) {
                    Some(k) => {
                        declared_kind = Some(k);
                        i += s;
                    }
                    None => return usage_err(&format!("invalid --kind '{v}'")),
                },
                Err(code) => return code,
            },
            "--class" => match take_value("--class", val_opt, args, i) {
                Ok((v, s)) => {
                    if let Some((u_raw, c_raw)) = v.split_once('=') {
                        let Ok(u) = UnitName::new(u_raw) else {
                            return usage_err(&format!("invalid unit in --class '{v}'"));
                        };
                        let Some(c) = ChangeClass::parse(c_raw) else {
                            return usage_err(&format!("invalid class in --class '{v}'"));
                        };
                        unit_classes.insert(u, c);
                    } else if let Some(c) = ChangeClass::parse(v) {
                        global_class = Some(c);
                    } else {
                        return usage_err(&format!(
                            "invalid --class '{v}' (expected feature|fix|<unit>=<class>)"
                        ));
                    }
                    i += s;
                }
                Err(code) => return code,
            },
            "--actor" => match take_value("--actor", val_opt, args, i) {
                Ok((v, s)) => {
                    actor_raw = v.to_string();
                    i += s;
                }
                Err(code) => return code,
            },
            "--env" | "--channel" => match take_value(flag, val_opt, args, i) {
                Ok((_v, s)) => i += s,
                Err(code) => return code,
            },
            "--repo-unit-tags" => {
                if val_opt.is_some() {
                    return usage_err("--repo-unit-tags does not take a value");
                }
                i += step;
            }
            "--include-unchanged" => {
                if val_opt.is_some() {
                    return usage_err("--include-unchanged does not take a value");
                }
                include_unchanged = true;
                i += step;
            }
            "--no-latest" if !prerelease_only => {
                if val_opt.is_some() {
                    return usage_err("--no-latest does not take a value");
                }
                no_latest = true;
                i += step;
            }
            "--no-github" => {
                if val_opt.is_some() {
                    return usage_err("--no-github does not take a value");
                }
                no_github = true;
                i += step;
            }
            "--dry-run" => {
                if val_opt.is_some() {
                    return usage_err("--dry-run does not take a value");
                }
                common.dry_run = true;
                i += step;
            }
            "--format" => match parse_format_flag(val_opt, args, i, &mut common.format) {
                Ok(s) => i += s,
                Err(code) => return code,
            },
            "--repo-dir" | "--remote" | "--ledger-ref" | "--repo" | "--enrollment"
            | "--max-attempts" => match parse_common_value(flag, val_opt, args, i, &mut common) {
                Ok(s) => i += s,
                Err(code) => return code,
            },
            other => {
                return usage_err(&format!("unexpected argument '{other}' for 'fleet {verb}'"));
            }
        }
    }

    // Strict mutual-exclusion and completeness checks before any side effect.
    if from_tag.is_some() && evidence_path.is_some() {
        return usage_err("--from and --evidence are mutually exclusive");
    }
    if artifact_opt.is_some() && units.len() > 1 {
        return usage_err("--artifact may only be used with a single --unit");
    }
    if units.is_empty() && from_tag.is_none() {
        return usage_err(&format!("fleet {verb} requires --unit <id>[,<id>...]"));
    }
    if evidence_path.is_none() && from_tag.is_none() {
        return usage_err(&format!("fleet {verb} requires --evidence <file|->"));
    }

    let ref_kind = match RefKind::from_branch_name(&ref_name) {
        Ok(r) => r,
        Err(refusal) => return refusal_err(common.format, refusal.code(), &refusal.to_string()),
    };
    let actor = match Slug::from_raw(&actor_raw) {
        Ok(s) => s,
        Err(_) => {
            return refusal_err(
                common.format,
                "empty-slug",
                "actor slug is empty after normalization",
            );
        }
    };

    let enrollment = load_enrollment(&common.enrollment, &units);
    let stage = if prerelease_only {
        Stage::PreReleaseOnly
    } else if let Some(from) = from_tag {
        Stage::Promote { from }
    } else {
        Stage::OneGo
    };

    let (sha, unit_requests) = if matches!(stage, Stage::Promote { .. }) {
        let placeholder = sha_opt.unwrap_or_else(|| Sha::full(&"0".repeat(40)).expect("zero sha"));
        (placeholder, Vec::new())
    } else {
        let Some(sha) = sha_opt else {
            return usage_err(&format!("fleet {verb} requires --sha <40-hex>"));
        };
        let ev_path = evidence_path.expect("checked above");
        let ev_raw = match read_evidence_source(&ev_path) {
            Ok(s) => s,
            Err(e) => return usage_err(&e),
        };
        let evidences = match Evidence::parse_single_or_set(&ev_raw) {
            Ok(v) => v,
            Err(e) => return usage_err(&e),
        };
        let mut ev_by_unit: BTreeMap<String, Evidence> = BTreeMap::new();
        for ev in evidences {
            ev_by_unit.insert(ev.unit.clone(), ev);
        }
        let mut reqs = Vec::new();
        for u in &units {
            let Some(ev) = ev_by_unit.remove(u.as_str()) else {
                return refusal_err(
                    common.format,
                    "evidence-missing",
                    &format!("evidence missing for unit '{u}'"),
                );
            };
            let ev_art = match Digest::parse(&ev.artifact_digest) {
                Ok(d) => d,
                Err(e) => {
                    return usage_err(&format!("invalid evidence artifact_digest for '{u}': {e}"));
                }
            };
            if let Some(flag_art) = &artifact_opt {
                if flag_art != &ev_art {
                    return refusal_err(
                        common.format,
                        "evidence-mismatch",
                        &format!("--artifact disagrees with evidence artifact_digest for '{u}'"),
                    );
                }
            }
            let ih = if units.len() == 1 && input_hash_opt.is_some() {
                input_hash_opt.clone()
            } else {
                ev.input_hash.as_deref().and_then(|s| Digest::parse(s).ok())
            };
            let explicit = unit_classes.get(u).copied().or(global_class);
            reqs.push(UnitRequest {
                unit: u.clone(),
                artifact: ev_art,
                input_hash: ih,
                evidence: ev,
                class: ClassEvidence {
                    explicit,
                    merged: Vec::new(),
                },
                include_unchanged,
                requested_core: None,
            });
        }
        (sha, reqs)
    };

    let clock = SystemClock;
    let now = clock.now();
    let known = enrollment.enrolled.clone();
    let gh_repo_empty = common.gh_repo_is_empty();
    let git = GitCli::new(common.repo_dir, common.remote, known);
    let gh = GhCli::new(common.gh_repo.unwrap_or_default());
    let grand = default_grandfathered();
    let engine = Engine {
        git: &git,
        gh: &gh,
        clock: &clock,
        cfg: EngineConfig {
            max_attempts: common.max_attempts,
            ledger_ref: common.ledger_ref,
            dry_run: common.dry_run,
            github_sync: !no_github && !gh_repo_empty,
            ..EngineConfig::default()
        },
        grandfathered: &grand,
    };

    let req = ReleaseRequest {
        sha: sha.clone(),
        ref_kind,
        declared_kind,
        units: unit_requests,
        stage,
        latest: !prerelease_only && !no_latest,
        actor,
        run: read_ci_run(),
        tool: format!("fleet-release {}", env!("CARGO_PKG_VERSION")),
        now,
        enrollment,
        batch: Some(sha.to_string()),
    };

    match engine.release(&req) {
        Ok(res) => {
            emit_result(common.format, &res);
            EXIT_OK
        }
        Err(e) => map_engine_error(common.format, e),
    }
}

trait GhEmptyHelper {
    fn gh_repo_is_empty(&self) -> bool;
}

impl GhEmptyHelper for CommonOpts {
    fn gh_repo_is_empty(&self) -> bool {
        self.gh_repo.as_deref().is_none_or(str::is_empty)
    }
}

fn emit_result(format: OutputFormat, res: &ReleaseResult) {
    if format == OutputFormat::Json {
        println!("{}", serde_json::to_string_pretty(res).unwrap_or_default());
    } else {
        println!(
            "release: noop={} dry_run={} kind={} repo_tag={} units={} attempts={}",
            res.noop,
            res.dry_run,
            res.kind,
            res.repo_tag.as_deref().unwrap_or("none"),
            res.unit_tags.len(),
            res.attempts
        );
    }
}

fn map_engine_error(format: OutputFormat, err: EngineError) -> i32 {
    match err {
        EngineError::Refused(rs) => {
            if format == OutputFormat::Json {
                let codes: Vec<&str> = rs.iter().map(|r| r.code()).collect();
                println!(
                    "{}",
                    json!({
                        "schema": "fleet-release-error/v1",
                        "exit_code": EXIT_REFUSED,
                        "codes": codes,
                        "refusals": rs,
                        "tags_landed": false,
                    })
                );
            } else {
                for r in rs {
                    eprintln!("refused: {r}");
                }
            }
            EXIT_REFUSED
        }
        EngineError::CasExhausted { attempts } => {
            if format == OutputFormat::Json {
                println!(
                    "{}",
                    json!({
                        "schema": "fleet-release-error/v1",
                        "exit_code": EXIT_RETRYABLE,
                        "code": "cas-exhausted",
                        "attempts": attempts,
                        "tags_landed": false,
                    })
                );
            } else {
                eprintln!("retryable: CAS push exhausted after {attempts} attempts");
            }
            EXIT_RETRYABLE
        }
        EngineError::GithubSyncFailed {
            tags_landed,
            detail,
        } => backend_err(format, &detail, tags_landed),
        EngineError::Backend(e) => backend_err(format, &e.to_string(), false),
    }
}

fn refusal_err(format: OutputFormat, code: &str, detail: &str) -> i32 {
    if format == OutputFormat::Json {
        println!(
            "{}",
            json!({
                "schema": "fleet-release-error/v1",
                "exit_code": EXIT_REFUSED,
                "codes": [code],
                "detail": detail,
                "tags_landed": false,
            })
        );
    } else {
        eprintln!("refused ({code}): {detail}");
    }
    EXIT_REFUSED
}

fn backend_err(format: OutputFormat, detail: &str, tags_landed: bool) -> i32 {
    if format == OutputFormat::Json {
        println!(
            "{}",
            json!({
                "schema": "fleet-release-error/v1",
                "exit_code": EXIT_BACKEND,
                "code": "backend-error",
                "detail": detail,
                "tags_landed": tags_landed,
            })
        );
    } else {
        eprintln!("error (tags_landed={tags_landed}): {detail}");
    }
    EXIT_BACKEND
}

fn usage_err(msg: &str) -> i32 {
    eprintln!("error: {msg}");
    EXIT_USAGE
}

fn is_help(arg: &str) -> bool {
    arg == "-h" || arg == "--help"
}

fn split_flag<'a>(args: &'a [String], i: usize) -> (&'a str, Option<&'a str>, usize) {
    let raw = args[i].as_str();
    if let Some((k, v)) = raw.split_once('=') {
        (k, Some(v), 1)
    } else {
        (raw, None, 1)
    }
}

fn take_value<'a>(
    flag: &str,
    inline: Option<&'a str>,
    args: &'a [String],
    i: usize,
) -> Result<(&'a str, usize), i32> {
    if let Some(v) = inline {
        if v.is_empty() {
            return Err(usage_err(&format!(
                "flag '{flag}' requires a non-empty value"
            )));
        }
        Ok((v, 1))
    } else if let Some(next) = args.get(i + 1) {
        Ok((next.as_str(), 2))
    } else {
        Err(usage_err(&format!("flag '{flag}' requires a value")))
    }
}

fn parse_format_flag(
    inline: Option<&str>,
    args: &[String],
    i: usize,
    out: &mut OutputFormat,
) -> Result<usize, i32> {
    let (v, step) = take_value("--format", inline, args, i)?;
    match v {
        "text" => *out = OutputFormat::Text,
        "json" => *out = OutputFormat::Json,
        other => {
            return Err(usage_err(&format!(
                "invalid --format '{other}' (expected text|json)"
            )));
        }
    }
    Ok(step)
}

fn parse_common_value(
    flag: &str,
    inline: Option<&str>,
    args: &[String],
    i: usize,
    common: &mut CommonOpts,
) -> Result<usize, i32> {
    let (v, step) = take_value(flag, inline, args, i)?;
    match flag {
        "--repo-dir" => common.repo_dir = PathBuf::from(v),
        "--remote" => common.remote = v.to_string(),
        "--repo" => common.gh_repo = Some(v.to_string()),
        "--ledger-ref" => common.ledger_ref = v.to_string(),
        "--enrollment" => common.enrollment = PathBuf::from(v),
        "--max-attempts" => {
            let n: u32 = v
                .parse()
                .map_err(|_| usage_err(&format!("invalid --max-attempts '{v}'")))?;
            if n == 0 {
                return Err(usage_err("--max-attempts must be >= 1"));
            }
            common.max_attempts = n;
        }
        _ => unreachable!(),
    }
    Ok(step)
}

fn read_evidence_source(path: &str) -> Result<String, String> {
    if path == "-" {
        let mut buf = String::new();
        io::stdin()
            .read_to_string(&mut buf)
            .map_err(|e| format!("read stdin evidence: {e}"))?;
        Ok(buf)
    } else {
        fs::read_to_string(path).map_err(|e| format!("read evidence '{path}': {e}"))
    }
}

fn load_enrollment(path: &Path, fallback_units: &[UnitName]) -> Enrollment {
    if let Ok(raw) = fs::read_to_string(path) {
        if let Ok(val) = serde_json::from_str::<Value>(&raw) {
            if let Some(arr) = val.get("units").and_then(Value::as_array) {
                let mut enrolled = BTreeSet::new();
                for item in arr {
                    if let Some(id) = item.get("id").and_then(Value::as_str) {
                        if let Ok(u) = UnitName::new(id) {
                            enrolled.insert(u);
                        }
                    }
                }
                if !enrolled.is_empty() {
                    return Enrollment::new(enrolled);
                }
            }
        }
    }
    Enrollment::new(fallback_units.iter().cloned().collect())
}

fn read_ci_run() -> Option<(u64, u32)> {
    let id = std::env::var("GITHUB_RUN_ID").ok()?.parse::<u64>().ok()?;
    let attempt = std::env::var("GITHUB_RUN_ATTEMPT")
        .ok()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(1);
    Some((id, attempt))
}

fn git_short_head(repo_dir: &Path) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo_dir)
        .args(["rev-parse", "--short=7", "HEAD"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn git_is_dirty(repo_dir: &Path) -> Option<bool> {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo_dir)
        .args(["status", "--porcelain"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(!out.stdout.is_empty())
}
