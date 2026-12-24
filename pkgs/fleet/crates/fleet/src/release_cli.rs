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
    AttemptRequest, ChangeClass, ClassEvidence, Clock, Core, DEFAULT_LEDGER_REF, DeployKind,
    DeriveBranch, Digest, Engine, EngineConfig, EngineError, Enrollment, Evidence, GhCli, GitCli,
    RefKind, ReleaseRequest, ReleaseResult, Sha, Slug, Stage, SystemClock, TagState, TagStore,
    UnitName, UnitRequest, default_grandfathered, derive_version, parse_core,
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
usage: fleet build --unit <id> [--commit|--dirty] [--repo-dir <dir>] [--deploy-dir <dir>] [--enrollment <path>] [--format text|json]

Computes the derived local build version (R-PRE-5). Never compiles locally.
Exits 3 if the working tree or unit deploy directory is dirty unless --commit or --dirty is passed.";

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
    let mut deploy_dir: Option<PathBuf> = None;
    let mut enrollment: Option<PathBuf> = None;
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
            "--deploy-dir" => match take_value("--deploy-dir", val_opt, args, i) {
                Ok((v, s)) => {
                    deploy_dir = Some(PathBuf::from(v));
                    i += s;
                }
                Err(code) => return code,
            },
            "--enrollment" => match take_value("--enrollment", val_opt, args, i) {
                Ok((v, s)) => {
                    enrollment = Some(PathBuf::from(v));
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

    let report = match compute_build_report(
        &repo_dir,
        unit.as_str(),
        allow_dirty,
        require_commit,
        deploy_dir.as_deref(),
        enrollment.as_deref(),
    ) {
        Ok(r) => r,
        Err(BuildError::Dirty(dirty_state)) => {
            return build_dirty_refusal(format, unit.as_str(), &dirty_state);
        }
        Err(BuildError::Failure {
            exit_code,
            code,
            detail,
        }) => return build_error_exit(format, exit_code, code, &detail),
    };

    if format == OutputFormat::Json {
        println!(
            "{}",
            json!({
                "unit": report.unit,
                "version": report.version,
                "sha": report.sha,
                "base_version": report.base_version,
                "distance": report.distance,
                "branch": report.branch,
                "dirty": report.dirty,
                "shallow": report.shallow,
                "warnings": report.warnings,
                "tree_dirty": report.dirty_state.tree_dirty,
                "deploy_dir_dirty": report.dirty_state.deploy_dir_dirty,
                "deploy_dir_checked": report.dirty_state.deploy_dir_checked,
                "dirty_deploy_paths": report.dirty_state.dirty_deploy_paths,
                "unrelated_dirty_paths": report.dirty_state.unrelated_dirty_paths,
                "note": "local build version stamp only; remote compilation runs via fleet queue dispatch",
            })
        );
    } else {
        for w in &report.warnings {
            eprintln!("warning: {w}");
        }
        println!("{}", report.version);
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

fn git_stdout(repo_dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo_dir)
        .args(args)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn git_short_head(repo_dir: &Path) -> Option<String> {
    git_stdout(repo_dir, &["rev-parse", "--short=7", "HEAD"]).filter(|s| !s.is_empty())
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

#[derive(Debug, Clone, PartialEq, Eq)]
struct UnitPaths {
    paths: Vec<String>,
    excludes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DirtyState {
    tree_dirty: bool,
    deploy_dir_dirty: bool,
    deploy_dir_checked: bool,
    dirty_deploy_paths: Vec<String>,
    unrelated_dirty_paths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum BuildError {
    Dirty(DirtyState),
    Failure {
        exit_code: i32,
        code: &'static str,
        detail: String,
    },
}

impl BuildError {
    fn usage(code: &'static str, detail: impl Into<String>) -> Self {
        Self::Failure {
            exit_code: EXIT_USAGE,
            code,
            detail: detail.into(),
        }
    }

    fn git(detail: impl Into<String>) -> Self {
        Self::Failure {
            exit_code: EXIT_REFUSED,
            code: "git-error",
            detail: detail.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum GitStatusError {
    NotAGitRepo,
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct BuildGitInfo {
    last_clean: Option<Core>,
    distance: u64,
    short_sha: Option<String>,
    branch: Option<String>,
    shallow: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct BuildReport {
    unit: String,
    version: String,
    sha: Option<String>,
    base_version: Option<String>,
    distance: u64,
    branch: Option<String>,
    dirty: bool,
    shallow: bool,
    warnings: Vec<String>,
    dirty_state: DirtyState,
}

fn compute_build_report(
    repo_dir: &Path,
    unit: &str,
    allow_dirty: bool,
    require_commit: bool,
    explicit_deploy_dir: Option<&Path>,
    explicit_enrollment: Option<&Path>,
) -> Result<BuildReport, BuildError> {
    let dirty_state =
        inspect_dirty_state(repo_dir, unit, explicit_deploy_dir, explicit_enrollment)?;
    let any_dirty = dirty_state.tree_dirty || dirty_state.deploy_dir_dirty;
    if any_dirty && !allow_dirty && !require_commit {
        return Err(BuildError::Dirty(dirty_state));
    }

    let git_info = resolve_build_git_info(repo_dir, unit);
    let effective_dirty = any_dirty && allow_dirty;
    let on_clean_tag = git_info.last_clean.is_some() && git_info.distance == 0 && !effective_dirty;
    let derive_branch = classify_build_branch(git_info.branch.as_deref(), on_clean_tag);
    let version = derive_version(
        git_info.last_clean,
        git_info.distance,
        git_info.short_sha.as_deref(),
        &derive_branch,
        effective_dirty,
    );

    let mut warnings = Vec::new();
    if git_info.shallow {
        if git_info.last_clean.is_none() {
            warnings.push(format!(
                "shallow git repository: history is truncated and no {unit}/v* tag is visible; derived version/distance is non-authoritative (run git fetch --unshallow)"
            ));
        } else {
            warnings.push(
                "shallow git repository: history is truncated; derived version/distance may be incomplete if tags lie outside shallow history".to_string(),
            );
        }
    }

    Ok(BuildReport {
        unit: unit.to_string(),
        version,
        sha: git_info.short_sha,
        base_version: git_info.last_clean.map(|c| c.bare_string()),
        distance: git_info.distance,
        branch: git_info.branch,
        dirty: effective_dirty,
        shallow: git_info.shallow,
        warnings,
        dirty_state,
    })
}

fn build_error_exit(format: OutputFormat, exit_code: i32, code: &str, detail: &str) -> i32 {
    if format == OutputFormat::Json {
        println!(
            "{}",
            json!({
                "schema": "fleet-release-error/v1",
                "exit_code": exit_code,
                "codes": [code],
                "detail": detail,
                "tags_landed": false,
            })
        );
    } else {
        eprintln!("error ({code}): {detail}");
    }
    exit_code
}

fn build_dirty_refusal(format: OutputFormat, unit: &str, state: &DirtyState) -> i32 {
    let (code, detail) = if state.deploy_dir_dirty {
        let sample = format_path_sample(&state.dirty_deploy_paths);
        (
            "dirty-deploy-dir",
            format!(
                "deploy directory for unit '{unit}' is dirty ({sample}); pass --dirty or --commit (R-PRE-5)"
            ),
        )
    } else if state.deploy_dir_checked {
        let sample = format_path_sample(&state.unrelated_dirty_paths);
        (
            "dirty-tree",
            format!(
                "working tree is dirty (deploy dir for unit '{unit}' is clean; unrelated: {sample}); pass --dirty or --commit (R-PRE-5)"
            ),
        )
    } else {
        let sample = format_path_sample(&state.unrelated_dirty_paths);
        (
            "dirty-tree",
            format!("working tree is dirty ({sample}); pass --dirty or --commit (R-PRE-5)"),
        )
    };

    if format == OutputFormat::Json {
        println!(
            "{}",
            json!({
                "schema": "fleet-release-error/v1",
                "exit_code": EXIT_REFUSED,
                "codes": [code],
                "detail": detail,
                "tags_landed": false,
                "tree_dirty": state.tree_dirty,
                "deploy_dir_dirty": state.deploy_dir_dirty,
                "deploy_dir_checked": state.deploy_dir_checked,
                "dirty_deploy_paths": state.dirty_deploy_paths,
                "unrelated_dirty_paths": state.unrelated_dirty_paths,
            })
        );
    } else {
        eprintln!("refused ({code}): {detail}");
    }
    EXIT_REFUSED
}

fn format_path_sample(paths: &[String]) -> String {
    const MAX: usize = 5;
    if paths.is_empty() {
        return "uncommitted changes".to_string();
    }
    if paths.len() <= MAX {
        paths.join(", ")
    } else {
        format!("{}, (+{} more)", paths[..MAX].join(", "), paths.len() - MAX)
    }
}

/// Parse a clean `<unit>/v0.<minor>.<patch>` tag scoped strictly to `unit`.
fn parse_unit_tag(unit: &str, tag: &str) -> Option<Core> {
    let ver = tag.strip_prefix(unit)?.strip_prefix("/v")?;
    parse_core(ver).ok()
}

/// Parse `git describe` output for `unit`, returning the matched tag string alongside
/// `(Core, distance, Option<hash>)`. Accepts both `--long` (`<unit>/v0.4.2-7-g1a2b3c4`)
/// and exact (`<unit>/v0.4.2`) forms; hashes must be strictly ASCII hex digits.
fn parse_unit_describe_with_tag<'a>(
    unit: &str,
    output: &'a str,
) -> Option<(&'a str, Core, u64, Option<String>)> {
    let text = output.trim();
    if let Some(core) = parse_unit_tag(unit, text) {
        return Some((text, core, 0, None));
    }
    let (head, hash) = text.rsplit_once("-g")?;
    if hash.is_empty() || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let (tag_text, dist_text) = head.rsplit_once('-')?;
    let core = parse_unit_tag(unit, tag_text)?;
    let distance = dist_text.parse::<u64>().ok()?;
    Some((tag_text, core, distance, Some(hash.to_string())))
}

/// Parse `git describe` output for `unit`, accepting both `--long`
/// (`<unit>/v0.4.2-7-g1a2b3c4`) and exact (`<unit>/v0.4.2`) forms.
#[cfg(test)]
fn parse_unit_describe(unit: &str, output: &str) -> Option<(Core, u64, Option<String>)> {
    parse_unit_describe_with_tag(unit, output).map(|(_, core, dist, hash)| (core, dist, hash))
}

/// Return the highest valid clean `<unit>/v0.<minor>.<patch>` tag pointing at `commit_ref`.
fn highest_valid_unit_tag_at(repo_dir: &Path, unit: &str, commit_ref: &str) -> Option<Core> {
    let pattern = format!("{unit}/v*");
    let tags = git_stdout(
        repo_dir,
        &["tag", "--list", &pattern, "--points-at", commit_ref],
    )?;
    tags.lines()
        .filter_map(|line| parse_unit_tag(unit, line.trim()))
        .max()
}

/// Classify the branch for `derive_version`.
/// Exact clean tag wins; detached HEAD / empty / `main` / `master` map to `Main`.
/// Feature branch names use spec §7.3.1 slugification (max 39 chars).
fn classify_build_branch(branch: Option<&str>, on_clean_tag: bool) -> DeriveBranch {
    if on_clean_tag {
        return DeriveBranch::Tag;
    }
    match branch {
        None | Some("") | Some("main") | Some("master") => DeriveBranch::Main,
        Some(other) => {
            let slug = Slug::from_raw(other)
                .unwrap_or_else(|_| Slug::from_raw("feature").expect("feature slug"));
            DeriveBranch::Feature(slug)
        }
    }
}

/// Resolve nearest valid `<unit>/v*` clean tag, commit distance, short SHA, branch, and
/// shallow-clone state. Never panics on detached HEAD, unborn repos, missing tags, or missing git.
fn resolve_build_git_info(repo_dir: &Path, unit: &str) -> BuildGitInfo {
    let branch = git_stdout(repo_dir, &["branch", "--show-current"]).filter(|s| !s.is_empty());
    let shallow = git_stdout(repo_dir, &["rev-parse", "--is-shallow-repository"])
        .is_some_and(|s| s == "true");
    let pattern = format!("{unit}/v*");

    if let Some((matched_tag, core, distance, desc_hash)) = git_stdout(
        repo_dir,
        &[
            "describe",
            "--tags",
            "--long",
            "--abbrev=7",
            "--match",
            &pattern,
        ],
    )
    .and_then(|out| {
        parse_unit_describe_with_tag(unit, &out).map(|(t, c, d, h)| (t.to_string(), c, d, h))
    }) {
        // `git describe` breaks ties at a commit by annotated-over-lightweight and tagger
        // date instead of semver. Re-enumerate all `<unit>/v*` tags pointing at the same
        // commit so `0.10.0` always beats `0.2.0`.
        let target_ref = if distance == 0 {
            "HEAD".to_string()
        } else {
            format!("refs/tags/{matched_tag}^{{commit}}")
        };
        let best_core = highest_valid_unit_tag_at(repo_dir, unit, &target_ref)
            .map(|c| c.max(core))
            .unwrap_or(core);
        let short_sha = desc_hash.or_else(|| git_short_head(repo_dir));
        return BuildGitInfo {
            last_clean: Some(best_core),
            distance,
            short_sha,
            branch,
            shallow,
        };
    }

    // Fallback when a nearer malformed/prerelease tag matching `<unit>/v*`
    // caused `parse_unit_describe_with_tag` to reject `git describe`'s selection.
    if let Some((core, distance)) = find_nearest_valid_unit_tag(repo_dir, unit) {
        return BuildGitInfo {
            last_clean: Some(core),
            distance,
            short_sha: git_short_head(repo_dir),
            branch,
            shallow,
        };
    }

    // Pre-first-tag fallback: monotonic repo commit count + HEAD short SHA.
    let distance = git_stdout(repo_dir, &["rev-list", "--count", "HEAD"])
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let short_sha = git_short_head(repo_dir);
    BuildGitInfo {
        last_clean: None,
        distance,
        short_sha,
        branch,
        shallow,
    }
}

fn find_nearest_valid_unit_tag(repo_dir: &Path, unit: &str) -> Option<(Core, u64)> {
    let pattern = format!("{unit}/v*");
    let tags = git_stdout(repo_dir, &["tag", "--list", &pattern, "--merged", "HEAD"])?;
    let mut best: Option<(u64, Core)> = None;
    for line in tags.lines() {
        let tag = line.trim();
        let Some(core) = parse_unit_tag(unit, tag) else {
            continue;
        };
        let range = format!("{tag}..HEAD");
        let Some(distance) = git_stdout(repo_dir, &["rev-list", "--count", &range])
            .and_then(|s| s.parse::<u64>().ok())
        else {
            continue;
        };
        let wins = match best {
            None => true,
            Some((bd, bc)) => distance < bd || (distance == bd && core > bc),
        };
        if wins {
            best = Some((distance, core));
        }
    }
    best.map(|(distance, core)| (core, distance))
}

fn git_toplevel(dir: &Path) -> Option<PathBuf> {
    let top = git_stdout(dir, &["rev-parse", "--show-toplevel"])?;
    if top.is_empty() {
        return None;
    }
    let p = PathBuf::from(top);
    Some(fs::canonicalize(&p).unwrap_or(p))
}

fn git_status_paths_checked(
    dir: &Path,
    pathspec: Option<&str>,
) -> Result<Vec<String>, GitStatusError> {
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(dir)
        .args(["status", "--porcelain=v1", "-z", "-uall"]);
    if let Some(spec) = pathspec {
        cmd.arg("--").arg(spec);
    }
    let out = cmd
        .output()
        .map_err(|e| GitStatusError::Failed(format!("failed to execute git: {e}")))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if stderr.to_ascii_lowercase().contains("not a git repository") {
            return Err(GitStatusError::NotAGitRepo);
        }
        let detail = if stderr.is_empty() {
            format!("git status exited with status {}", out.status)
        } else {
            stderr
        };
        return Err(GitStatusError::Failed(detail));
    }
    Ok(parse_porcelain_z(&out.stdout))
}

/// Parse NUL-delimited `git status --porcelain=v1 -z` output into unique sorted paths.
/// For renames/copies (`R`/`C`), records both destination and original paths.
fn parse_porcelain_z(bytes: &[u8]) -> Vec<String> {
    let tokens: Vec<&[u8]> = bytes.split(|&b| b == 0).collect();
    let mut paths = BTreeSet::new();
    let mut i = 0;
    while i < tokens.len() {
        let tok = tokens[i];
        if tok.len() >= 4 && tok[2] == b' ' {
            let x = tok[0];
            let y = tok[1];
            let path = String::from_utf8_lossy(&tok[3..]).into_owned();
            if !path.is_empty() {
                paths.insert(path);
            }
            if matches!(x, b'R' | b'C') || matches!(y, b'R' | b'C') {
                if let Some(orig) = tokens.get(i + 1) {
                    if !orig.is_empty() {
                        paths.insert(String::from_utf8_lossy(orig).into_owned());
                    }
                    i += 1;
                }
            }
        }
        i += 1;
    }
    paths.into_iter().collect()
}

fn load_unit_paths_checked(
    enrollment_path: &Path,
    unit: &str,
    explicit: bool,
) -> Result<Option<UnitPaths>, BuildError> {
    let raw = match fs::read_to_string(enrollment_path) {
        Ok(s) => s,
        Err(e) if explicit => {
            return Err(BuildError::usage(
                "enrollment-not-found",
                format!(
                    "failed to read explicit --enrollment '{}': {e}",
                    enrollment_path.display()
                ),
            ));
        }
        Err(_) => return Ok(None),
    };
    let val: Value = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(e) if explicit => {
            return Err(BuildError::usage(
                "invalid-enrollment",
                format!(
                    "failed to parse explicit --enrollment '{}': {e}",
                    enrollment_path.display()
                ),
            ));
        }
        Err(_) => return Ok(None),
    };
    let Some(units) = val.get("units").and_then(Value::as_array) else {
        return if explicit {
            Err(BuildError::usage(
                "invalid-enrollment",
                format!(
                    "explicit --enrollment '{}' is missing a 'units' array",
                    enrollment_path.display()
                ),
            ))
        } else {
            Ok(None)
        };
    };
    let Some(entry) = units
        .iter()
        .find(|item| item.get("id").and_then(Value::as_str) == Some(unit))
    else {
        return if explicit {
            Err(BuildError::usage(
                "enrollment-unit-not-found",
                format!(
                    "unit '{unit}' not found in explicit --enrollment '{}'",
                    enrollment_path.display()
                ),
            ))
        } else {
            Ok(None)
        };
    };
    let paths = entry
        .get("paths")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let excludes = entry
        .get("excludes")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if paths.is_empty() {
        return if explicit {
            Err(BuildError::usage(
                "enrollment-unit-no-paths",
                format!(
                    "unit '{unit}' in explicit --enrollment '{}' has no 'paths' entries",
                    enrollment_path.display()
                ),
            ))
        } else {
            Ok(None)
        };
    }
    Ok(Some(UnitPaths { paths, excludes }))
}

/// Resolve `--deploy-dir` strictly against `repo_dir` when relative (never falling back to CWD).
fn resolve_explicit_deploy_dir(repo_dir: &Path, raw: &Path) -> PathBuf {
    if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        repo_dir.join(raw)
    }
}

fn normalize_lexical(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(c) => out.push(c),
        }
    }
    out
}

/// Canonicalize the deepest existing ancestor of `path` and append the missing tail lexically.
/// Handles deleted tracked directories inside a repo even when `/tmp` is symlinked.
fn resolve_canonical_or_lexical(repo_dir: &Path, resolved: &Path) -> PathBuf {
    if let Ok(c) = fs::canonicalize(resolved) {
        return c;
    }
    let abs = if resolved.is_absolute() {
        normalize_lexical(resolved)
    } else {
        let base = fs::canonicalize(repo_dir).unwrap_or_else(|_| repo_dir.to_path_buf());
        normalize_lexical(&base.join(resolved))
    };
    let mut tail = Vec::new();
    let mut cur = abs.as_path();
    while !cur.exists() {
        match (cur.file_name(), cur.parent()) {
            (Some(name), Some(parent)) => {
                tail.push(name.to_os_string());
                cur = parent;
            }
            _ => break,
        }
    }
    let mut out = fs::canonicalize(cur).unwrap_or_else(|_| cur.to_path_buf());
    for part in tail.into_iter().rev() {
        out.push(part);
    }
    out
}

fn prefix_unit_paths(unit_paths: UnitPaths, prefix: &str) -> UnitPaths {
    if prefix.is_empty() {
        return unit_paths;
    }
    let add = |p: String| {
        if p.starts_with('/') {
            p
        } else {
            format!("{prefix}/{p}")
        }
    };
    UnitPaths {
        paths: unit_paths.paths.into_iter().map(add).collect(),
        excludes: unit_paths.excludes.into_iter().map(add).collect(),
    }
}

fn inspect_dirty_state(
    repo_dir: &Path,
    unit: &str,
    explicit_deploy_dir: Option<&Path>,
    explicit_enrollment: Option<&Path>,
) -> Result<DirtyState, BuildError> {
    let (repo_dirty_paths, repo_toplevel) = match git_status_paths_checked(repo_dir, None) {
        Ok(paths) => (paths, git_toplevel(repo_dir)),
        Err(GitStatusError::NotAGitRepo) => (Vec::new(), None),
        Err(GitStatusError::Failed(detail)) => return Err(BuildError::git(detail)),
    };
    let tree_dirty = !repo_dirty_paths.is_empty();

    if let Some(raw_deploy) = explicit_deploy_dir {
        let resolved = resolve_explicit_deploy_dir(repo_dir, raw_deploy);
        let exists = resolved.exists();
        let target_path = resolve_canonical_or_lexical(repo_dir, &resolved);

        // If the deploy dir sits inside `repo_dir`'s git worktree, classify against the
        // git toplevel so monorepo-subdir `--repo-dir` values match porcelain paths accurately.
        if let Some(ref canon_toplevel) = repo_toplevel {
            if let Ok(rel) = target_path.strip_prefix(canon_toplevel) {
                let rel_str = path_to_slash(rel);
                let unit_paths = if rel_str.is_empty() {
                    UnitPaths {
                        paths: vec!["**".to_string()],
                        excludes: Vec::new(),
                    }
                } else if exists && target_path.is_file() {
                    UnitPaths {
                        paths: vec![rel_str],
                        excludes: Vec::new(),
                    }
                } else {
                    UnitPaths {
                        paths: vec![rel_str.clone(), format!("{rel_str}/**")],
                        excludes: Vec::new(),
                    }
                };
                let state = classify_repo_dirty_paths(tree_dirty, &repo_dirty_paths, &unit_paths);
                if !exists && !state.deploy_dir_dirty {
                    return Err(BuildError::usage(
                        "deploy-dir-not-found",
                        format!(
                            "explicit --deploy-dir '{}' does not exist",
                            resolved.display()
                        ),
                    ));
                }
                return Ok(state);
            }
        }

        if !exists {
            return Err(BuildError::usage(
                "deploy-dir-not-found",
                format!(
                    "explicit --deploy-dir '{}' does not exist",
                    resolved.display()
                ),
            ));
        }

        // External deploy dir outside `repo_dir`'s git repo: scope `git status` strictly
        // to that directory or file so dirty sibling directories never leak in.
        let (check_dir, pathspec) = if target_path.is_file() {
            let parent = target_path.parent().ok_or_else(|| {
                BuildError::usage(
                    "invalid-deploy-dir",
                    format!(
                        "explicit --deploy-dir '{}' has no parent directory",
                        resolved.display()
                    ),
                )
            })?;
            let fname = target_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .ok_or_else(|| {
                    BuildError::usage(
                        "invalid-deploy-dir",
                        format!(
                            "explicit --deploy-dir '{}' has no file name",
                            resolved.display()
                        ),
                    )
                })?;
            (parent, fname)
        } else {
            (target_path.as_path(), ".".to_string())
        };

        return match git_status_paths_checked(check_dir, Some(&pathspec)) {
            Ok(ext_dirty) => Ok(DirtyState {
                tree_dirty,
                deploy_dir_dirty: !ext_dirty.is_empty(),
                deploy_dir_checked: true,
                dirty_deploy_paths: ext_dirty,
                unrelated_dirty_paths: repo_dirty_paths,
            }),
            Err(GitStatusError::NotAGitRepo) => Err(BuildError::usage(
                "deploy-dir-not-git",
                format!(
                    "explicit --deploy-dir '{}' is not inside a git repository",
                    resolved.display()
                ),
            )),
            Err(GitStatusError::Failed(detail)) => Err(BuildError::git(format!(
                "failed to check git status for explicit --deploy-dir '{}': {detail}",
                resolved.display()
            ))),
        };
    }

    let (enrollment_path, is_explicit) = match explicit_enrollment {
        Some(p) => (p.to_path_buf(), true),
        None => (repo_dir.join("deploy/units.json"), false),
    };
    if let Some(mut unit_paths) = load_unit_paths_checked(&enrollment_path, unit, is_explicit)? {
        if let Some(ref canon_toplevel) = repo_toplevel {
            if let Ok(canon_repo) = fs::canonicalize(repo_dir) {
                if let Ok(rel_repo) = canon_repo.strip_prefix(canon_toplevel) {
                    let rel_repo_str = path_to_slash(rel_repo);
                    if !rel_repo_str.is_empty() {
                        let enroll_under_repo = fs::canonicalize(&enrollment_path)
                            .is_ok_and(|ce| ce.starts_with(&canon_repo));
                        if enroll_under_repo {
                            unit_paths = prefix_unit_paths(unit_paths, &rel_repo_str);
                        }
                    }
                }
            }
        }
        return Ok(classify_repo_dirty_paths(
            tree_dirty,
            &repo_dirty_paths,
            &unit_paths,
        ));
    }

    Ok(DirtyState {
        tree_dirty,
        deploy_dir_dirty: false,
        deploy_dir_checked: false,
        dirty_deploy_paths: Vec::new(),
        unrelated_dirty_paths: repo_dirty_paths,
    })
}

/// Match a porcelain dirty path against a unit glob pattern.
/// In addition to `glob_matches`, a trailing `dir/**` also matches `dir` itself so dirty
/// submodules (gitlinks) emitted by `git status` as bare `dir` are caught without changing
/// `glob_matches` parity with `fleet-units`.
fn matches_dirty_path(pattern: &str, path: &str) -> bool {
    if glob_matches(pattern, path) {
        return true;
    }
    if let Some(root) = pattern.strip_suffix("/**") {
        if !root.is_empty() && glob_matches(root, path) {
            return true;
        }
    }
    false
}

fn classify_repo_dirty_paths(
    tree_dirty: bool,
    repo_dirty_paths: &[String],
    unit_paths: &UnitPaths,
) -> DirtyState {
    let mut dirty_deploy_paths = Vec::new();
    let mut unrelated_dirty_paths = Vec::new();
    for p in repo_dirty_paths {
        let included = unit_paths
            .paths
            .iter()
            .any(|pat| matches_dirty_path(pat, p));
        let excluded = unit_paths
            .excludes
            .iter()
            .any(|pat| matches_dirty_path(pat, p));
        if included && !excluded {
            dirty_deploy_paths.push(p.clone());
        } else {
            unrelated_dirty_paths.push(p.clone());
        }
    }
    DirtyState {
        tree_dirty,
        deploy_dir_dirty: !dirty_deploy_paths.is_empty(),
        deploy_dir_checked: true,
        dirty_deploy_paths,
        unrelated_dirty_paths,
    }
}

fn path_to_slash(path: &Path) -> String {
    path.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// Match a slash-separated repo-relative path against a unit glob pattern
/// (`**` matches zero or more path segments; `*` and `?` operate within one segment).
fn glob_matches(pattern: &str, path: &str) -> bool {
    let norm_path = path.trim_end_matches('/');
    let pat_segs: Vec<&str> = pattern.split('/').filter(|s| !s.is_empty()).collect();
    let path_segs: Vec<&str> = norm_path.split('/').filter(|s| !s.is_empty()).collect();
    if pat_segs.is_empty() || path_segs.is_empty() {
        return false;
    }
    glob_match_segments(&pat_segs, &path_segs)
}

fn glob_match_segments(pat: &[&str], path: &[&str]) -> bool {
    let (mut pi, mut si) = (0usize, 0usize);
    let (mut star_pi, mut star_si) = (None, 0usize);
    while si < path.len() {
        if pi < pat.len() && pat[pi] == "**" {
            star_pi = Some(pi);
            star_si = si;
            pi += 1;
        } else if pi < pat.len() && segment_matches(pat[pi], path[si]) {
            pi += 1;
            si += 1;
        } else if let Some(sp) = star_pi {
            star_si += 1;
            si = star_si;
            pi = sp + 1;
        } else {
            return false;
        }
    }
    // Match fleet-units/src/glob.rs: trailing `dir/**` must match at least one
    // segment beneath `dir/` (so `pkgs/fleet/**` rejects `pkgs/fleet`), while
    // bare `**` (pi == 0) matches every non-empty path.
    if pi < pat.len() && pat[pi] == "**" {
        return pi == 0;
    }
    pi == pat.len()
}

fn segment_matches(pat: &str, seg: &str) -> bool {
    let pb = pat.as_bytes();
    let sb = seg.as_bytes();
    let (mut pi, mut si) = (0usize, 0usize);
    let (mut star_pi, mut star_si) = (None, 0usize);
    while si < sb.len() {
        if pi < pb.len() && (pb[pi] == b'?' || pb[pi] == sb[si]) {
            pi += 1;
            si += 1;
        } else if pi < pb.len() && pb[pi] == b'*' {
            star_pi = Some(pi);
            star_si = si;
            pi += 1;
        } else if let Some(sp) = star_pi {
            star_si += 1;
            si = star_si;
            pi = sp + 1;
        } else {
            return false;
        }
    }
    while pi < pb.len() && pb[pi] == b'*' {
        pi += 1;
    }
    pi == pb.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use fleet_release::is_dirty_version_string;
    use proptest::prelude::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "fleet-build-test-{label}-{}-{id}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).expect("create temp dir");
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .expect("spawn git");
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn init_repo(dir: &Path) {
        git(dir, &["init", "-b", "main"]);
        git(dir, &["config", "user.email", "test@example.com"]);
        git(dir, &["config", "user.name", "Fleet Test"]);
    }

    fn write_and_commit(dir: &Path, rel: &str, content: &str, msg: &str) -> String {
        let full = dir.join(rel);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        fs::write(&full, content).expect("write file");
        git(dir, &["add", rel]);
        git(dir, &["commit", "-m", msg]);
        git(dir, &["rev-parse", "--short=7", "HEAD"])
    }

    fn write_units_json(dir: &Path) -> PathBuf {
        let path = dir.join("deploy/units.json");
        fs::create_dir_all(path.parent().unwrap()).expect("create deploy dir");
        fs::write(
            &path,
            serde_json::to_string_pretty(&json!({
                "schema": "deploy-units/v1",
                "units": [
                    {
                        "id": "fleet",
                        "paths": ["pkgs/fleet/**"],
                        "excludes": ["pkgs/fleet/hosted-worker/**"]
                    },
                    {
                        "id": "other",
                        "paths": ["pkgs/other/**"],
                        "excludes": []
                    }
                ]
            }))
            .unwrap(),
        )
        .expect("write units.json");
        path
    }

    fn unwrap_dirty(res: Result<BuildReport, BuildError>) -> DirtyState {
        match res {
            Err(BuildError::Dirty(state)) => state,
            other => panic!("expected BuildError::Dirty, got {other:?}"),
        }
    }

    #[test]
    fn exact_tag_distance_zero_is_clean_version() {
        // Oracle: R-PRE-4 / R-PRE-5 / #5790 §1 — exact <unit>/v0.Y.Z tag, clean -> 0.Y.Z.
        let tmp = TempDir::new("exact-tag");
        init_repo(tmp.path());
        write_and_commit(tmp.path(), "pkgs/fleet/a.rs", "fn a() {}\n", "init");
        git(tmp.path(), &["tag", "fleet/v0.4.2"]);

        let report =
            compute_build_report(tmp.path(), "fleet", false, false, None, None).expect("ok");
        assert_eq!(report.version, "0.4.2");
        assert_eq!(report.base_version.as_deref(), Some("0.4.2"));
        assert_eq!(report.distance, 0);
        assert_eq!(report.branch.as_deref(), Some("main"));
        assert!(!report.dirty);
        assert!(!report.shallow);
        assert!(report.warnings.is_empty());
    }

    #[test]
    fn multi_tag_at_head_picks_highest_semver_regardless_of_tag_kind_or_date() {
        // Oracle: #5790 / semver tie-break — fleet/v0.10.0 beats fleet/v0.2.0 whether
        // lightweight vs annotated or older vs newer tagger date.
        let tmp = TempDir::new("multi-tag-head");
        init_repo(tmp.path());
        write_and_commit(tmp.path(), "pkgs/fleet/a.rs", "fn a() {}\n", "init");
        // Lightweight v0.10.0 + annotated v0.2.0 (git describe prefers annotated).
        git(tmp.path(), &["tag", "fleet/v0.10.0"]);
        git(
            tmp.path(),
            &["tag", "-a", "fleet/v0.2.0", "-m", "older semver"],
        );

        let report =
            compute_build_report(tmp.path(), "fleet", false, false, None, None).expect("ok");
        assert_eq!(report.version, "0.10.0");
        assert_eq!(report.base_version.as_deref(), Some("0.10.0"));
        assert_eq!(report.distance, 0);

        // Also verify when tags sit on an ancestor commit behind HEAD.
        let head = write_and_commit(tmp.path(), "pkgs/fleet/a.rs", "fn a() { 2 }\n", "next");
        let report_dist =
            compute_build_report(tmp.path(), "fleet", false, false, None, None).expect("ok");
        assert_eq!(report_dist.version, format!("0.10.1-dev.1+g{head}"));
        assert_eq!(report_dist.base_version.as_deref(), Some("0.10.0"));
        assert_eq!(report_dist.distance, 1);

        // Older annotated v0.11.0 + newer annotated v0.3.0 on HEAD.
        let tmp2 = TempDir::new("multi-tag-date");
        init_repo(tmp2.path());
        write_and_commit(tmp2.path(), "pkgs/fleet/a.rs", "1\n", "c1");
        let run_dated = |tag: &str, date: &str| {
            let out = Command::new("git")
                .arg("-C")
                .arg(tmp2.path())
                .env("GIT_COMMITTER_DATE", date)
                .args(["tag", "-a", tag, "-m", tag])
                .output()
                .expect("spawn git");
            assert!(out.status.success());
        };
        run_dated("fleet/v0.11.0", "2026-01-01T00:00:00Z");
        run_dated("fleet/v0.3.0", "2026-06-01T00:00:00Z");
        let report2 =
            compute_build_report(tmp2.path(), "fleet", false, false, None, None).expect("ok");
        assert_eq!(report2.version, "0.11.0");
    }

    #[test]
    fn tag_plus_commits_derives_next_patch_dev_distance() {
        // Oracle: R-PRE-4 / #5790 §1 — N commits after <unit>/v0.Y.Z on main
        // produces 0.Y.(Z+1)-dev.N+g<short>.
        let tmp = TempDir::new("tag-dist");
        init_repo(tmp.path());
        write_and_commit(tmp.path(), "pkgs/fleet/a.rs", "1\n", "c1");
        git(tmp.path(), &["tag", "fleet/v0.4.2"]);
        write_and_commit(tmp.path(), "pkgs/fleet/a.rs", "2\n", "c2");
        let head = write_and_commit(tmp.path(), "pkgs/fleet/a.rs", "3\n", "c3");

        let report =
            compute_build_report(tmp.path(), "fleet", false, false, None, None).expect("ok");
        assert_eq!(report.version, format!("0.4.3-dev.2+g{head}"));
        assert_eq!(report.base_version.as_deref(), Some("0.4.2"));
        assert_eq!(report.distance, 2);
        assert!(!is_dirty_version_string(&report.version));
    }

    #[test]
    fn unit_tag_scoping_ignores_other_units_and_malformed_nearer_tags() {
        // Oracle: #5790 scoping & PR #8630 fallback — another unit's tag never versions
        // this unit, and a nearer prerelease/malformed tag does not hide an older valid tag.
        let tmp = TempDir::new("tag-scope");
        init_repo(tmp.path());
        write_and_commit(tmp.path(), "pkgs/fleet/a.rs", "1\n", "c1");
        git(tmp.path(), &["tag", "fleet/v0.2.0"]);
        write_and_commit(tmp.path(), "pkgs/fleet/a.rs", "2\n", "c2");
        git(tmp.path(), &["tag", "fleet/v0.2.1-dev.1+main.g0000000"]);
        git(tmp.path(), &["tag", "other/v0.9.9"]);
        let head = write_and_commit(tmp.path(), "pkgs/fleet/a.rs", "3\n", "c3");

        let report =
            compute_build_report(tmp.path(), "fleet", false, false, None, None).expect("ok");
        assert_eq!(report.version, format!("0.2.1-dev.2+g{head}"));
        assert_eq!(report.base_version.as_deref(), Some("0.2.0"));
        assert_eq!(report.distance, 2);
    }

    #[test]
    fn no_tags_falls_back_to_0_1_0_dev_with_commit_count() {
        // Oracle: #8566 pre-first-tag fallback — 0.1.0-dev.<count>+g<short>.
        let tmp = TempDir::new("no-tags");
        init_repo(tmp.path());
        write_and_commit(tmp.path(), "a.txt", "1\n", "c1");
        write_and_commit(tmp.path(), "a.txt", "2\n", "c2");
        let head = write_and_commit(tmp.path(), "a.txt", "3\n", "c3");

        let report =
            compute_build_report(tmp.path(), "fleet", false, false, None, None).expect("ok");
        assert_eq!(report.version, format!("0.1.0-dev.3+g{head}"));
        assert_eq!(report.base_version, None);
        assert_eq!(report.distance, 3);
    }

    #[test]
    fn detached_head_defaults_to_main_class_without_branch_slug() {
        // Oracle: #5790 §1 / derived_version.rs — detached HEAD off a tag is Main class.
        let tmp = TempDir::new("detached");
        init_repo(tmp.path());
        write_and_commit(tmp.path(), "a.txt", "1\n", "c1");
        git(tmp.path(), &["tag", "fleet/v0.1.0"]);
        let head = write_and_commit(tmp.path(), "a.txt", "2\n", "c2");
        git(tmp.path(), &["checkout", "--detach", "HEAD"]);

        let report =
            compute_build_report(tmp.path(), "fleet", false, false, None, None).expect("ok");
        assert_eq!(report.version, format!("0.1.1-dev.1+g{head}"));
        assert_eq!(report.branch, None);
    }

    #[test]
    fn feature_branch_slug_is_sanitized_per_spec_7_3_1() {
        // Oracle: spec §7.3.1 — lowercase, maximal non-[a-z0-9-] runs -> '-',
        // trim edges, cap 39 chars, re-trim trailing '-'.
        let tmp = TempDir::new("branch-slug");
        init_repo(tmp.path());
        write_and_commit(tmp.path(), "a.txt", "1\n", "c1");
        git(tmp.path(), &["tag", "fleet/v0.3.0"]);
        git(tmp.path(), &["checkout", "-b", "Feature/My_Branch!!-25901"]);
        let head = write_and_commit(tmp.path(), "a.txt", "2\n", "c2");

        let report =
            compute_build_report(tmp.path(), "fleet", false, false, None, None).expect("ok");
        assert_eq!(
            report.version,
            format!("0.3.1-dev.1+g{head}.feature-my-branch-25901")
        );
        assert_eq!(report.branch.as_deref(), Some("Feature/My_Branch!!-25901"));
    }

    #[test]
    fn non_git_directory_falls_back_gracefully_without_panicking() {
        // Oracle: R-PRE-4 history-less fallback — 0.1.0-dev, no panic.
        let tmp = TempDir::new("no-git");
        let report =
            compute_build_report(tmp.path(), "fleet", false, false, None, None).expect("ok");
        assert_eq!(report.version, "0.1.0-dev");
        assert_eq!(report.sha, None);
        assert_eq!(report.base_version, None);
        assert_eq!(report.distance, 0);
        assert!(!report.dirty);
    }

    #[test]
    fn dirty_deploy_dir_vs_unrelated_dirty_file_vs_excluded_path() {
        // Oracle: #25901 & R-PRE-5 — distinguish dirty target unit deploy dir,
        // excluded sub-unit path, unrelated dirty file, and clean repo.
        let tmp = TempDir::new("dirty-scope");
        init_repo(tmp.path());
        let units = write_units_json(tmp.path());
        write_and_commit(tmp.path(), "pkgs/fleet/lib.rs", "pub fn f() {}\n", "c1");
        write_and_commit(
            tmp.path(),
            "pkgs/fleet/hosted-worker/index.js",
            "export default {};\n",
            "c2",
        );
        write_and_commit(tmp.path(), "pkgs/other/main.rs", "fn main() {}\n", "c3");
        write_and_commit(
            tmp.path(),
            "deploy/units.json",
            &fs::read_to_string(&units).unwrap(),
            "c4",
        );
        git(tmp.path(), &["tag", "fleet/v0.5.0"]);

        // 1. Clean repo succeeds with clean metadata.
        let clean =
            compute_build_report(tmp.path(), "fleet", false, false, None, None).expect("clean");
        assert_eq!(clean.version, "0.5.0");
        assert!(clean.dirty_state.deploy_dir_checked);
        assert!(!clean.dirty_state.deploy_dir_dirty);
        assert!(!clean.dirty_state.tree_dirty);

        // 2. Unrelated dirty file fails with tree_dirty=true, deploy_dir_dirty=false.
        fs::write(
            tmp.path().join("pkgs/other/main.rs"),
            "fn main() { /* dirty */ }\n",
        )
        .unwrap();
        let err = unwrap_dirty(compute_build_report(
            tmp.path(),
            "fleet",
            false,
            false,
            None,
            None,
        ));
        assert!(err.tree_dirty);
        assert!(err.deploy_dir_checked);
        assert!(!err.deploy_dir_dirty);
        assert_eq!(err.unrelated_dirty_paths, vec!["pkgs/other/main.rs"]);
        assert!(err.dirty_deploy_paths.is_empty());

        // Restore other, dirty an excluded path under pkgs/fleet/hosted-worker/.
        git(tmp.path(), &["checkout", "--", "pkgs/other/main.rs"]);
        fs::write(
            tmp.path().join("pkgs/fleet/hosted-worker/index.js"),
            "// dirty\n",
        )
        .unwrap();
        let err_excl = unwrap_dirty(compute_build_report(
            tmp.path(),
            "fleet",
            false,
            false,
            None,
            None,
        ));
        assert!(err_excl.tree_dirty);
        assert!(!err_excl.deploy_dir_dirty);
        assert_eq!(
            err_excl.unrelated_dirty_paths,
            vec!["pkgs/fleet/hosted-worker/index.js"]
        );

        // 3. Dirty file inside fleet's deploy path sets deploy_dir_dirty=true.
        git(
            tmp.path(),
            &["checkout", "--", "pkgs/fleet/hosted-worker/index.js"],
        );
        fs::write(tmp.path().join("pkgs/fleet/untracked.rs"), "// new\n").unwrap();
        let err_unit = unwrap_dirty(compute_build_report(
            tmp.path(),
            "fleet",
            false,
            false,
            None,
            None,
        ));
        assert!(err_unit.tree_dirty);
        assert!(err_unit.deploy_dir_dirty);
        assert_eq!(err_unit.dirty_deploy_paths, vec!["pkgs/fleet/untracked.rs"]);

        // 4. --dirty marks .dirty on exact tag (0.5.1-dev.0+g<sha>.dirty).
        let dirty_ok =
            compute_build_report(tmp.path(), "fleet", true, false, None, None).expect("dirty ok");
        assert!(dirty_ok.dirty);
        assert!(dirty_ok.dirty_state.deploy_dir_dirty);
        assert!(dirty_ok.version.starts_with("0.5.1-dev.0+g"));
        assert!(dirty_ok.version.ends_with(".dirty"));
        assert!(is_dirty_version_string(&dirty_ok.version));

        // 5. --commit permits build without .dirty marker per BUILD_USAGE contract.
        let commit_ok =
            compute_build_report(tmp.path(), "fleet", false, true, None, None).expect("commit ok");
        assert!(!commit_ok.dirty);
        assert!(!is_dirty_version_string(&commit_ok.version));
    }

    #[test]
    fn external_dirty_deploy_dir_fails_even_when_repo_dir_is_clean() {
        // Oracle: R-PRE-5 / #25901 — dirty deploy dir fails even if repo_dir itself is clean.
        let repo = TempDir::new("ext-repo");
        init_repo(repo.path());
        write_and_commit(repo.path(), "README.md", "ok\n", "init");
        git(repo.path(), &["tag", "fleet/v0.1.0"]);

        let deploy = TempDir::new("ext-deploy");
        init_repo(deploy.path());
        write_and_commit(deploy.path(), "app.toml", "v = 1\n", "init");
        fs::write(deploy.path().join("app.toml"), "v = 2\n").unwrap();

        let err = unwrap_dirty(compute_build_report(
            repo.path(),
            "fleet",
            false,
            false,
            Some(deploy.path()),
            None,
        ));
        assert!(!err.tree_dirty);
        assert!(err.deploy_dir_checked);
        assert!(err.deploy_dir_dirty);
        assert_eq!(err.dirty_deploy_paths, vec!["app.toml"]);
    }

    #[test]
    fn external_subdir_deploy_dir_ignores_dirty_sibling_dir() {
        // Oracle: R-PRE-5 / challenger repro 2 — a clean subdir inside an external repo
        // must NOT fail due to dirty sibling files outside that subdir.
        let repo = TempDir::new("ext-sub-repo");
        init_repo(repo.path());
        write_and_commit(repo.path(), "README.md", "ok\n", "init");
        git(repo.path(), &["tag", "fleet/v0.1.0"]);

        let ext = TempDir::new("ext-sub-deploy");
        init_repo(ext.path());
        write_and_commit(ext.path(), "sub/app.toml", "v = 1\n", "sub");
        write_and_commit(ext.path(), "other/dirty.txt", "clean\n", "other");
        fs::write(ext.path().join("other/dirty.txt"), "dirty\n").unwrap();

        let report = compute_build_report(
            repo.path(),
            "fleet",
            false,
            false,
            Some(&ext.path().join("sub")),
            None,
        )
        .expect("clean external subdir should pass");
        assert!(!report.dirty_state.tree_dirty);
        assert!(report.dirty_state.deploy_dir_checked);
        assert!(!report.dirty_state.deploy_dir_dirty);
        assert!(report.dirty_state.dirty_deploy_paths.is_empty());

        // Dirtying inside the subdir itself must fail with dirty-deploy-dir.
        fs::write(ext.path().join("sub/app.toml"), "v = 2\n").unwrap();
        let err = unwrap_dirty(compute_build_report(
            repo.path(),
            "fleet",
            false,
            false,
            Some(&ext.path().join("sub")),
            None,
        ));
        assert!(err.deploy_dir_dirty);
        assert_eq!(err.dirty_deploy_paths, vec!["sub/app.toml"]);
    }

    #[test]
    fn monorepo_subdir_repo_dir_matches_git_toplevel_porcelain_paths() {
        // Oracle: challenger repro 3 — `--repo-dir mono/sub` must strip git toplevel
        // (`mono`), not `mono/sub`, so dirty `sub/pkgs/fleet/a.rs` triggers dirty-deploy-dir.
        let mono = TempDir::new("mono-sub");
        init_repo(mono.path());
        let sub = mono.path().join("sub");
        write_and_commit(mono.path(), "sub/pkgs/fleet/a.rs", "1\n", "init");
        let units = write_units_json(&sub);
        write_and_commit(
            mono.path(),
            "sub/deploy/units.json",
            &fs::read_to_string(&units).unwrap(),
            "units",
        );
        git(mono.path(), &["tag", "fleet/v0.2.0"]);
        fs::write(sub.join("pkgs/fleet/a.rs"), "dirty\n").unwrap();

        // Explicit --deploy-dir inside monorepo subdir.
        let err_explicit = unwrap_dirty(compute_build_report(
            &sub,
            "fleet",
            false,
            false,
            Some(&sub.join("pkgs/fleet")),
            None,
        ));
        assert!(err_explicit.deploy_dir_checked);
        assert!(err_explicit.deploy_dir_dirty);
        assert_eq!(err_explicit.dirty_deploy_paths, vec!["sub/pkgs/fleet/a.rs"]);

        // Default enrollment inside monorepo subdir.
        let err_enroll = unwrap_dirty(compute_build_report(
            &sub, "fleet", false, false, None, None,
        ));
        assert!(err_enroll.deploy_dir_checked);
        assert!(err_enroll.deploy_dir_dirty);
        assert_eq!(err_enroll.dirty_deploy_paths, vec!["sub/pkgs/fleet/a.rs"]);
    }

    #[test]
    fn deleted_or_missing_explicit_deploy_dir_and_enrollment_never_fail_open() {
        // Oracle: challenger repros 4, 5, 6 — deleted tracked deploy dir reports
        // dirty-deploy-dir; missing typo or non-git explicit deploy dir or missing/invalid
        // explicit enrollment returns non-zero Failure; relative deploy dir never uses CWD.
        let repo = TempDir::new("missing-deploy");
        init_repo(repo.path());
        write_and_commit(repo.path(), "pkgs/fleet/a.rs", "1\n", "init");
        git(repo.path(), &["tag", "fleet/v0.1.0"]);

        // 1. Clean repo + typo deploy dir -> Failure (exit 2, deploy-dir-not-found).
        let typo = compute_build_report(
            repo.path(),
            "fleet",
            false,
            false,
            Some(Path::new("pkgs/flet")),
            None,
        )
        .unwrap_err();
        assert!(matches!(
            typo,
            BuildError::Failure {
                exit_code: EXIT_USAGE,
                code: "deploy-dir-not-found",
                ..
            }
        ));

        // 2. Non-git external directory passed explicitly -> Failure (deploy-dir-not-git).
        let non_git = TempDir::new("ext-non-git");
        let not_git = compute_build_report(
            repo.path(),
            "fleet",
            false,
            false,
            Some(non_git.path()),
            None,
        )
        .unwrap_err();
        assert!(matches!(
            not_git,
            BuildError::Failure {
                exit_code: EXIT_USAGE,
                code: "deploy-dir-not-git",
                ..
            }
        ));

        // 3. Explicit missing enrollment file -> Failure (enrollment-not-found).
        let missing_enroll = compute_build_report(
            repo.path(),
            "fleet",
            false,
            false,
            None,
            Some(&repo.path().join("deploy/missing.json")),
        )
        .unwrap_err();
        assert!(matches!(
            missing_enroll,
            BuildError::Failure {
                exit_code: EXIT_USAGE,
                code: "enrollment-not-found",
                ..
            }
        ));

        // 4. Relative deploy dir strictly resolves against repo_dir (never CWD).
        let resolved = resolve_explicit_deploy_dir(repo.path(), Path::new("typo"));
        assert_eq!(resolved, repo.path().join("typo"));

        // 5. Deleted tracked deploy dir inside repo -> Dirty(deploy_dir_dirty=true).
        fs::remove_dir_all(repo.path().join("pkgs/fleet")).unwrap();
        let deleted = unwrap_dirty(compute_build_report(
            repo.path(),
            "fleet",
            false,
            false,
            Some(Path::new("pkgs/fleet")),
            None,
        ));
        assert!(deleted.deploy_dir_checked);
        assert!(deleted.deploy_dir_dirty);
        assert_eq!(deleted.dirty_deploy_paths, vec!["pkgs/fleet/a.rs"]);
    }

    #[test]
    fn dirty_submodule_root_matches_dir_glob_pattern() {
        // Oracle: challenger repro 7 — `git status -z` emits bare `pkgs/fleet` for a dirty
        // submodule root; `matches_dirty_path` catches it while `glob_matches` keeps parity.
        assert!(!glob_matches("pkgs/fleet/**", "pkgs/fleet"));
        assert!(matches_dirty_path("pkgs/fleet/**", "pkgs/fleet"));
        assert!(!matches_dirty_path("pkgs/fleet/**", "pkgs/fleet-other"));

        let state = classify_repo_dirty_paths(
            true,
            &["pkgs/fleet".to_string()],
            &UnitPaths {
                paths: vec!["pkgs/fleet/**".to_string()],
                excludes: Vec::new(),
            },
        );
        assert!(state.deploy_dir_dirty);
        assert_eq!(state.dirty_deploy_paths, vec!["pkgs/fleet"]);
    }

    #[test]
    fn shallow_clone_reports_shallow_true_and_warning() {
        // Oracle: challenger repro 9 — `--depth=1` clone behind a tag sets shallow=true and
        // emits a non-authoritative warning instead of silently pretending 0.1.0-dev.1 is exact.
        let origin = TempDir::new("shallow-origin");
        init_repo(origin.path());
        write_and_commit(origin.path(), "pkgs/fleet/a.rs", "1\n", "c1");
        git(origin.path(), &["tag", "fleet/v0.4.2"]);
        write_and_commit(origin.path(), "pkgs/fleet/a.rs", "2\n", "c2");

        let shallow_parent = TempDir::new("shallow-clone");
        let clone_dir = shallow_parent.path().join("repo");
        let origin_url = format!("file://{}", origin.path().display());
        let out = Command::new("git")
            .args([
                "clone",
                "--depth=1",
                &origin_url,
                clone_dir.to_str().unwrap(),
            ])
            .output()
            .expect("spawn git clone");
        assert!(
            out.status.success(),
            "clone failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );

        let report =
            compute_build_report(&clone_dir, "fleet", false, false, None, None).expect("ok");
        assert!(report.shallow);
        assert!(!report.warnings.is_empty());
        assert!(report.warnings[0].contains("shallow git repository"));
    }

    #[test]
    fn porcelain_z_records_both_sides_of_rename() {
        // Oracle: git-status-z — a rename across a unit boundary marks both paths dirty.
        let raw = b"R  other/new.rs\0pkgs/fleet/old.rs\0?? pkgs/other/a file.txt\0";
        let got = parse_porcelain_z(raw);
        assert_eq!(
            got,
            vec![
                "other/new.rs".to_string(),
                "pkgs/fleet/old.rs".to_string(),
                "pkgs/other/a file.txt".to_string(),
            ]
        );
    }

    #[test]
    fn glob_matches_respects_directory_boundaries() {
        // Oracle: deploy-units path matching — `pkgs/fleet/**` must not match `pkgs/fleet-other/**`.
        assert!(glob_matches("pkgs/fleet/**", "pkgs/fleet/a.rs"));
        assert!(glob_matches("pkgs/fleet/**", "pkgs/fleet/sub/b.rs"));
        assert!(glob_matches("pkgs/fleet/**", "pkgs/fleet/nested/"));
        assert!(!glob_matches("pkgs/fleet/**", "pkgs/fleet-other/a.rs"));
        assert!(!glob_matches("pkgs/fleet/**", "pkgs/fleet"));
        assert!(glob_matches("scripts/a.sh", "scripts/a.sh"));
        assert!(!glob_matches("scripts/a.sh", "scripts/a.sh.bak"));
        assert!(glob_matches("pkgs/*/src/**", "pkgs/id/src/lib.rs"));
        assert!(!glob_matches("pkgs/*/src/**", "pkgs/id/sub/src/lib.rs"));
    }

    proptest! {
        #[test]
        fn oracle_parse_unit_describe_round_trip(
            unit in "[a-z][a-z0-9-]{0,12}",
            minor in 0u64..50,
            patch in 0u64..50,
            distance in 0u64..200,
            hash in "[0-9a-f]{7,12}",
        ) {
            // Oracle: derivation-shape / unit tag scoping — formatted describe output
            // round-trips identically for the owning unit (both exact and --long forms),
            // rejects prefix collisions (`{unit}x`, `{unit}-foo`), and rejects non-hex hashes.
            let exact = format!("{unit}/v0.{minor}.{patch}\n");
            prop_assert_eq!(
                parse_unit_describe(&unit, &exact),
                Some((Core::new(minor, patch), 0, None))
            );

            let line = format!("{unit}/v0.{minor}.{patch}-{distance}-g{hash}\n");
            let parsed = parse_unit_describe(&unit, &line);
            prop_assert_eq!(
                parsed,
                Some((Core::new(minor, patch), distance, Some(hash.clone())))
            );
            let other = format!("{unit}x");
            prop_assert_eq!(parse_unit_describe(&other, &line), None);
            let hyphen_collision = format!("{unit}-foo");
            prop_assert_eq!(parse_unit_describe(&hyphen_collision, &line), None);
            let other_line = format!("{unit}-foo/v0.{minor}.{patch}-{distance}-g{hash}\n");
            prop_assert_eq!(parse_unit_describe(&unit, &other_line), None);

            let non_hex = format!("{unit}/v0.{minor}.{patch}-{distance}-gZZZZZZZ\n");
            prop_assert_eq!(parse_unit_describe(&unit, &non_hex), None);
        }

        #[test]
        fn oracle_build_branch_slug_is_bounded_and_semver_safe(
            raw in "[A-Za-z0-9/_!@#\\-\\.é日🔥]{0,80}",
            on_clean_tag in any::<bool>(),
        ) {
            // Oracle: spec §7.3.1 — on_clean_tag=true always yields Tag; otherwise
            // classification yields either Main (empty/main/master) or a lowercase
            // [a-z0-9-] slug <= 39 chars with no leading/trailing '-'.
            let arg = if raw.is_empty() { None } else { Some(raw.as_str()) };
            match classify_build_branch(arg, on_clean_tag) {
                DeriveBranch::Tag => {
                    prop_assert!(on_clean_tag);
                }
                DeriveBranch::Main => {
                    prop_assert!(!on_clean_tag);
                    prop_assert!(matches!(arg, None | Some("") | Some("main") | Some("master")));
                }
                DeriveBranch::Feature(slug) => {
                    prop_assert!(!on_clean_tag);
                    let s = slug.as_str();
                    prop_assert!(!s.is_empty());
                    prop_assert!(s.len() <= fleet_release::SLUG_MAX_LEN);
                    prop_assert!(!s.starts_with('-') && !s.ends_with('-'));
                    prop_assert!(s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'));
                }
            }
        }
    }
}
