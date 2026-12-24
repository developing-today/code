//! `fleet deploy` CLI handler: `plan`, `registry check`, and read-only `host` verbs.
//!
//! Strict argument contract (`doc/agents/operator-script-argument-contract.md`, #3352):
//! - Declares the entire command line for every verb below.
//! - Parses strictly BEFORE any filesystem read, `git` subprocess, or write.
//! - `--opt=value` and `--opt value` are parsed through one code path.
//! - Rejects unknown flags, duplicate flags, missing/empty values, stray
//!   positionals, non-immutable `--sha` / `--base-sha`, invalid `--format`,
//!   empty/duplicate/invalid `--units` elements, and `--no-dependents` without
//!   `--units` with exit code 2 naming the offending argument.
//!
//! Declared grammar:
//! - `fleet deploy plan --sha <40|64-lower-hex> [--repo DIR] [--registry FILE]
//!      [--records FILE] [--base-sha <40|64-lower-hex>] [--units a,b,...]
//!      [--no-dependents] [--force] [--format json|text] [--explain]`
//! - `fleet deploy registry check [--repo DIR] [--sha <40|64-lower-hex>]
//!      [--registry FILE] [--format json|text]`
//! - `fleet deploy host check --manifest FILE [--ledger FILE] [--target NAME]
//!      [--attestation FILE] [--format json|text]`
//! - `fleet deploy host plan --manifest FILE [--previous FILE] [--ledger FILE]
//!      [--target NAME] [--attestation FILE] [--rollback] [--format json|text]`
//! - `fleet deploy host diff --from FILE --to FILE [--format json|text]`
//!
//! Exit codes:
//! - 0: success
//! - 2: usage error (before any IO)
//! - 3: plan contains `blocked` or `promote_allowed == false` (plan still printed),
//!      or host validation/plan/diff returned a fail-closed refusal
//! - 4: invalid registry/records, unreadable input file or git snapshot, or registry coverage gap

// deploy_host lives in the lib target (pub mod deploy_host in
// lib.rs); including it here via #[path] broke its `mod json;`
// submodule resolution in the bin crate (E0583, #30255).
use fleet::deploy_host::{
    GenerationLedger, HostManifest, RefusalReason, check_release_claim, diff_manifests,
    is_valid_unit_name, plan_host_deploy, plan_host_rollback,
};
use fleet_units::coverage::{check_registry, format_check_text};
use fleet_units::git::{check_ancestry, load_snapshot, read_blob_from_snapshot, resolve_head_sha};
use fleet_units::hash::sha256_hex;
use fleet_units::model::{Records, Registry};
use fleet_units::planner::{PlanOptions, format_plan_text, plan};
use fleet_units::snapshot::validate_immutable_sha;
use fleet_units::validate::is_valid_unit_id;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const EXIT_OK: i32 = 0;
const EXIT_USAGE: i32 = 2;
const EXIT_BLOCKED: i32 = 3;
const EXIT_INVALID: i32 = 4;

const DEFAULT_REGISTRY_PATH: &str = "deploy/units.json";

const PLAN_USAGE: &str = "\
usage: fleet deploy plan --sha <40|64-lower-hex> [--repo DIR] [--registry FILE]
       [--records FILE] [--base-sha <40|64-lower-hex>] [--units a,b,...]
       [--no-dependents] [--force] [--format json|text] [--explain]";

const REGISTRY_CHECK_USAGE: &str = "\
usage: fleet deploy registry check [--repo DIR] [--sha <40|64-lower-hex>]
       [--registry FILE] [--format json|text]";

const HOST_CHECK_USAGE: &str = "\
usage: fleet deploy host check --manifest FILE [--ledger FILE] [--target NAME]
       [--attestation FILE] [--format json|text]";

const HOST_PLAN_USAGE: &str = "\
usage: fleet deploy host plan --manifest FILE [--previous FILE] [--ledger FILE]
       [--target NAME] [--attestation FILE] [--rollback] [--format json|text]";

const HOST_DIFF_USAGE: &str = "\
usage: fleet deploy host diff --from FILE --to FILE [--format json|text]";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutputFormat {
    Json,
    Text,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Command {
    Help(String),
    Plan(PlanArgs),
    RegistryCheck(RegistryCheckArgs),
    HostCheck(HostCheckArgs),
    HostPlan(HostPlanArgs),
    HostDiff(HostDiffArgs),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PlanArgs {
    sha: String,
    repo: PathBuf,
    registry: Option<PathBuf>,
    records: Option<PathBuf>,
    base_sha: Option<String>,
    units: Option<BTreeSet<String>>,
    no_dependents: bool,
    force: bool,
    format: OutputFormat,
    explain: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RegistryCheckArgs {
    repo: PathBuf,
    sha: Option<String>,
    registry: Option<PathBuf>,
    format: OutputFormat,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct HostCheckArgs {
    manifest: PathBuf,
    ledger: Option<PathBuf>,
    target: Option<String>,
    attestation: Option<PathBuf>,
    format: OutputFormat,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct HostPlanArgs {
    manifest: PathBuf,
    previous: Option<PathBuf>,
    ledger: Option<PathBuf>,
    target: Option<String>,
    attestation: Option<PathBuf>,
    rollback: bool,
    format: OutputFormat,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct HostDiffArgs {
    from: PathBuf,
    to: PathBuf,
    format: OutputFormat,
}

pub fn run(args: &[String]) -> i32 {
    match parse(args) {
        Ok(Command::Help(text)) => {
            println!("{text}");
            EXIT_OK
        }
        Ok(Command::Plan(p)) => run_plan(p),
        Ok(Command::RegistryCheck(rc)) => run_registry_check(rc),
        Ok(Command::HostCheck(hc)) => run_host_check(hc),
        Ok(Command::HostPlan(hp)) => run_host_plan(hp),
        Ok(Command::HostDiff(hd)) => run_host_diff(hd),
        Err(msg) => {
            eprintln!("error: {msg}");
            EXIT_USAGE
        }
    }
}

fn split_opt(arg: &str) -> (&str, Option<&str>) {
    match arg.split_once('=') {
        Some((k, v)) => (k, Some(v)),
        None => (arg, None),
    }
}

fn take_value<'a>(
    flag: &str,
    inline: Option<&'a str>,
    iter: &mut std::slice::Iter<'a, String>,
) -> Result<&'a str, String> {
    let val = match inline {
        Some(v) => v,
        None => iter
            .next()
            .map(String::as_str)
            .ok_or_else(|| format!("option {flag} requires a value"))?,
    };
    if val.is_empty() {
        return Err(format!("option {flag} requires a non-empty value"));
    }
    Ok(val)
}

fn reject_dup(
    seen: &mut BTreeSet<&'static str>,
    key: &'static str,
    flag: &str,
) -> Result<(), String> {
    if !seen.insert(key) {
        return Err(format!("duplicate option {flag}"));
    }
    Ok(())
}

fn parse_format(val: &str) -> Result<OutputFormat, String> {
    match val {
        "json" => Ok(OutputFormat::Json),
        "text" => Ok(OutputFormat::Text),
        other => Err(format!("invalid --format {other:?}; expected json or text")),
    }
}

fn parse_units_list(val: &str) -> Result<BTreeSet<String>, String> {
    let mut out = BTreeSet::new();
    for raw in val.split(',') {
        if raw.is_empty() {
            return Err("--units contains an empty element".to_string());
        }
        if !is_valid_unit_id(raw) {
            return Err(format!("--units contains invalid unit id {raw:?}"));
        }
        if !out.insert(raw.to_string()) {
            return Err(format!("--units contains duplicate unit id {raw:?}"));
        }
    }
    if out.is_empty() {
        return Err("--units requires at least one unit id".to_string());
    }
    Ok(out)
}

fn parse(args: &[String]) -> Result<Command, String> {
    let Some(sub) = args.first() else {
        return Err(format!(
            "missing deploy subcommand (expected plan, registry, or host)\n{PLAN_USAGE}"
        ));
    };
    match sub.as_str() {
        "-h" | "--help" => {
            if args.len() > 1 {
                return Err(format!("unexpected argument {:?} after {sub}", args[1]));
            }
            Ok(Command::Help(format!(
                "{PLAN_USAGE}\n\n{REGISTRY_CHECK_USAGE}\n\n{HOST_CHECK_USAGE}\n\n{HOST_PLAN_USAGE}\n\n{HOST_DIFF_USAGE}"
            )))
        }
        "plan" => parse_plan(&args[1..]),
        "registry" => {
            let Some(verb) = args.get(1) else {
                return Err(format!(
                    "missing registry subcommand (expected check)\n{REGISTRY_CHECK_USAGE}"
                ));
            };
            match verb.as_str() {
                "-h" | "--help" => {
                    if args.len() > 2 {
                        return Err(format!("unexpected argument {:?} after {verb}", args[2]));
                    }
                    Ok(Command::Help(REGISTRY_CHECK_USAGE.to_string()))
                }
                "check" => parse_registry_check(&args[2..]),
                other => Err(format!(
                    "unknown deploy registry subcommand {other:?}\n{REGISTRY_CHECK_USAGE}"
                )),
            }
        }
        "host" => {
            let Some(verb) = args.get(1) else {
                return Err(format!(
                    "missing host subcommand (expected check, plan, or diff)\n{HOST_CHECK_USAGE}\n{HOST_PLAN_USAGE}\n{HOST_DIFF_USAGE}"
                ));
            };
            match verb.as_str() {
                "-h" | "--help" => {
                    if args.len() > 2 {
                        return Err(format!("unexpected argument {:?} after {verb}", args[2]));
                    }
                    Ok(Command::Help(format!(
                        "{HOST_CHECK_USAGE}\n\n{HOST_PLAN_USAGE}\n\n{HOST_DIFF_USAGE}"
                    )))
                }
                "check" => parse_host_check(&args[2..]),
                "plan" => parse_host_plan(&args[2..]),
                "diff" => parse_host_diff(&args[2..]),
                other => Err(format!(
                    "unknown deploy host subcommand {other:?}\n{HOST_CHECK_USAGE}\n{HOST_PLAN_USAGE}\n{HOST_DIFF_USAGE}"
                )),
            }
        }
        other => Err(format!(
            "unknown deploy subcommand {other:?} (expected plan, registry, or host)"
        )),
    }
}

fn parse_plan(args: &[String]) -> Result<Command, String> {
    let mut seen = BTreeSet::new();
    let mut help = false;
    let mut sha: Option<String> = None;
    let mut repo = PathBuf::from(".");
    let mut registry: Option<PathBuf> = None;
    let mut records: Option<PathBuf> = None;
    let mut base_sha: Option<String> = None;
    let mut units: Option<BTreeSet<String>> = None;
    let mut no_dependents = false;
    let mut force = false;
    let mut format = OutputFormat::Json;
    let mut explain = false;

    let mut iter = args.iter();
    while let Some(raw) = iter.next() {
        let (flag, inline) = split_opt(raw);
        match flag {
            "-h" | "--help" => {
                if inline.is_some() {
                    return Err(format!("option {flag} takes no value"));
                }
                help = true;
            }
            "--sha" => {
                reject_dup(&mut seen, "sha", "--sha")?;
                let v = take_value("--sha", inline, &mut iter)?;
                validate_immutable_sha(v).map_err(|e| format!("invalid --sha: {e}"))?;
                sha = Some(v.to_string());
            }
            "--repo" => {
                reject_dup(&mut seen, "repo", "--repo")?;
                repo = PathBuf::from(take_value("--repo", inline, &mut iter)?);
            }
            "--registry" => {
                reject_dup(&mut seen, "registry", "--registry")?;
                registry = Some(PathBuf::from(take_value("--registry", inline, &mut iter)?));
            }
            "--records" => {
                reject_dup(&mut seen, "records", "--records")?;
                records = Some(PathBuf::from(take_value("--records", inline, &mut iter)?));
            }
            "--base-sha" => {
                reject_dup(&mut seen, "base-sha", "--base-sha")?;
                let v = take_value("--base-sha", inline, &mut iter)?;
                validate_immutable_sha(v).map_err(|e| format!("invalid --base-sha: {e}"))?;
                base_sha = Some(v.to_string());
            }
            "--units" => {
                reject_dup(&mut seen, "units", "--units")?;
                units = Some(parse_units_list(take_value("--units", inline, &mut iter)?)?);
            }
            "--no-dependents" => {
                if inline.is_some() {
                    return Err("--no-dependents takes no value".to_string());
                }
                reject_dup(&mut seen, "no-dependents", "--no-dependents")?;
                no_dependents = true;
            }
            "--force" => {
                if inline.is_some() {
                    return Err("--force takes no value".to_string());
                }
                reject_dup(&mut seen, "force", "--force")?;
                force = true;
            }
            "--format" => {
                reject_dup(&mut seen, "format", "--format")?;
                format = parse_format(take_value("--format", inline, &mut iter)?)?;
            }
            "--explain" => {
                if inline.is_some() {
                    return Err("--explain takes no value".to_string());
                }
                reject_dup(&mut seen, "explain", "--explain")?;
                explain = true;
            }
            other if other.starts_with('-') => {
                return Err(format!("unknown option {other:?}\n{PLAN_USAGE}"));
            }
            positional => {
                return Err(format!(
                    "unexpected positional argument {positional:?}\n{PLAN_USAGE}"
                ));
            }
        }
    }

    if help {
        return Ok(Command::Help(PLAN_USAGE.to_string()));
    }

    let Some(sha) = sha else {
        return Err(format!("missing required option --sha\n{PLAN_USAGE}"));
    };
    if no_dependents && units.is_none() {
        return Err("--no-dependents requires --units".to_string());
    }

    Ok(Command::Plan(PlanArgs {
        sha,
        repo,
        registry,
        records,
        base_sha,
        units,
        no_dependents,
        force,
        format,
        explain,
    }))
}

fn parse_registry_check(args: &[String]) -> Result<Command, String> {
    let mut seen = BTreeSet::new();
    let mut help = false;
    let mut repo = PathBuf::from(".");
    let mut sha: Option<String> = None;
    let mut registry: Option<PathBuf> = None;
    let mut format = OutputFormat::Json;

    let mut iter = args.iter();
    while let Some(raw) = iter.next() {
        let (flag, inline) = split_opt(raw);
        match flag {
            "-h" | "--help" => {
                if inline.is_some() {
                    return Err(format!("option {flag} takes no value"));
                }
                help = true;
            }
            "--repo" => {
                reject_dup(&mut seen, "repo", "--repo")?;
                repo = PathBuf::from(take_value("--repo", inline, &mut iter)?);
            }
            "--sha" => {
                reject_dup(&mut seen, "sha", "--sha")?;
                let v = take_value("--sha", inline, &mut iter)?;
                validate_immutable_sha(v).map_err(|e| format!("invalid --sha: {e}"))?;
                sha = Some(v.to_string());
            }
            "--registry" => {
                reject_dup(&mut seen, "registry", "--registry")?;
                registry = Some(PathBuf::from(take_value("--registry", inline, &mut iter)?));
            }
            "--format" => {
                reject_dup(&mut seen, "format", "--format")?;
                format = parse_format(take_value("--format", inline, &mut iter)?)?;
            }
            other if other.starts_with('-') => {
                return Err(format!("unknown option {other:?}\n{REGISTRY_CHECK_USAGE}"));
            }
            positional => {
                return Err(format!(
                    "unexpected positional argument {positional:?}\n{REGISTRY_CHECK_USAGE}"
                ));
            }
        }
    }

    if help {
        return Ok(Command::Help(REGISTRY_CHECK_USAGE.to_string()));
    }

    Ok(Command::RegistryCheck(RegistryCheckArgs {
        repo,
        sha,
        registry,
        format,
    }))
}

fn load_registry_bytes(
    args_registry: Option<&PathBuf>,
    repo: &PathBuf,
    snapshot: Option<&fleet_units::snapshot::Snapshot>,
    prefer_file_default: bool,
) -> Result<(Vec<u8>, &'static str), String> {
    if let Some(path) = args_registry {
        let bytes = fs::read(path)
            .map_err(|e| format!("failed to read registry {}: {e}", path.display()))?;
        return Ok((bytes, "file"));
    }
    if prefer_file_default {
        let path = repo.join(DEFAULT_REGISTRY_PATH);
        let bytes = fs::read(&path)
            .map_err(|e| format!("failed to read registry {}: {e}", path.display()))?;
        return Ok((bytes, "file"));
    }
    let Some(snap) = snapshot else {
        return Err("missing snapshot for registry lookup".to_string());
    };
    let bytes = read_blob_from_snapshot(repo, snap, DEFAULT_REGISTRY_PATH)
        .map_err(|e| format!("failed to read {DEFAULT_REGISTRY_PATH} from snapshot: {e}"))?;
    Ok((bytes, "snapshot"))
}

fn run_plan(args: PlanArgs) -> i32 {
    let snapshot = match load_snapshot(&args.repo, &args.sha) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: {e}");
            return EXIT_INVALID;
        }
    };

    let (reg_bytes, reg_source) =
        match load_registry_bytes(args.registry.as_ref(), &args.repo, Some(&snapshot), false) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("error: {e}");
                return EXIT_INVALID;
            }
        };
    let reg_sha256 = sha256_hex(&reg_bytes);
    let reg_str = match std::str::from_utf8(&reg_bytes) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: registry is not valid UTF-8: {e}");
            return EXIT_INVALID;
        }
    };
    let registry = match Registry::from_json_str(reg_str) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: invalid registry: {e}");
            return EXIT_INVALID;
        }
    };

    // Validate requested --units IDs against the loaded registry.
    if let Some(req) = &args.units {
        let known: BTreeSet<&str> = registry.units.iter().map(|u| u.id.as_str()).collect();
        for id in req {
            if !known.contains(id.as_str()) {
                eprintln!("error: unknown unit id {id:?} in --units");
                return EXIT_USAGE;
            }
        }
    }

    let records = match &args.records {
        Some(path) => {
            let raw = match fs::read_to_string(path) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("error: failed to read records {}: {e}", path.display());
                    return EXIT_INVALID;
                }
            };
            match Records::from_json_str(&raw) {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("error: invalid records: {e}");
                    return EXIT_INVALID;
                }
            }
        }
        None => Records::default(),
    };

    let base_batch_snapshot = match &args.base_sha {
        Some(bsha) => match load_snapshot(&args.repo, bsha) {
            Ok(s) => Some(s),
            Err(e) => {
                eprintln!("error: failed to load --base-sha {bsha}: {e}");
                return EXIT_INVALID;
            }
        },
        None => None,
    };

    // Load baseline snapshots when needed for fallback recompute-at-sha or diff reasons.
    let mut baseline_snapshots = BTreeMap::new();
    let mut ancestry = BTreeMap::new();
    for (uid, rec) in &records.units {
        if let Some(rel) = &rec.last_released {
            if !baseline_snapshots.contains_key(&rel.sha) && rel.sha != args.sha {
                if let Ok(bs) = load_snapshot(&args.repo, &rel.sha) {
                    baseline_snapshots.insert(rel.sha.clone(), bs);
                }
            }
            ancestry.insert(uid.clone(), check_ancestry(&args.repo, &rel.sha, &args.sha));
        }
    }

    let opts = PlanOptions {
        registry_sha256: reg_sha256,
        registry_source: reg_source.to_string(),
        fleet_version: env!("CARGO_PKG_VERSION").to_string(),
        requested_units: args.units,
        no_dependents: args.no_dependents,
        force: args.force,
        base_batch_snapshot,
        baseline_snapshots,
        ancestry,
    };

    let result = match plan(&registry, &snapshot, &records, &opts) {
        Ok(p) => p,
        Err(errs) => {
            for e in errs {
                eprintln!("error: registry validation failed: {e}");
            }
            return EXIT_INVALID;
        }
    };

    match args.format {
        OutputFormat::Json => {
            println!(
                "{}",
                serde_json::to_string_pretty(&result).expect("plan json")
            );
        }
        OutputFormat::Text => {
            print!("{}", format_plan_text(&result, args.explain));
        }
    }

    if !result.promote_allowed || result.summary.blocked > 0 {
        EXIT_BLOCKED
    } else {
        EXIT_OK
    }
}

fn run_registry_check(args: RegistryCheckArgs) -> i32 {
    let sha_given = args.sha.is_some();
    let sha = match args.sha {
        Some(s) => s,
        None => match resolve_head_sha(&args.repo) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("error: {e}");
                return EXIT_INVALID;
            }
        },
    };

    let snapshot = match load_snapshot(&args.repo, &sha) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: {e}");
            return EXIT_INVALID;
        }
    };

    let (reg_bytes, reg_source) = match load_registry_bytes(
        args.registry.as_ref(),
        &args.repo,
        Some(&snapshot),
        !sha_given,
    ) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: {e}");
            return EXIT_INVALID;
        }
    };
    let reg_sha256 = sha256_hex(&reg_bytes);
    let reg_str = match std::str::from_utf8(&reg_bytes) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: registry is not valid UTF-8: {e}");
            return EXIT_INVALID;
        }
    };
    let registry = match Registry::from_json_str(reg_str) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: invalid registry: {e}");
            return EXIT_INVALID;
        }
    };

    let services_nix = read_blob_from_snapshot(&args.repo, &snapshot, "pkgs/deploy/services.nix")
        .ok()
        .and_then(|b| String::from_utf8(b).ok());

    let report = check_registry(
        &registry,
        &reg_sha256,
        reg_source,
        Some(&snapshot),
        services_nix.as_deref(),
    );

    match args.format {
        OutputFormat::Json => {
            println!(
                "{}",
                serde_json::to_string_pretty(&report).expect("check json")
            );
        }
        OutputFormat::Text => {
            print!("{}", format_check_text(&report));
        }
    }

    if report.ok { EXIT_OK } else { EXIT_INVALID }
}

fn parse_host_check(args: &[String]) -> Result<Command, String> {
    let mut seen = BTreeSet::new();
    let mut help = false;
    let mut manifest: Option<PathBuf> = None;
    let mut ledger: Option<PathBuf> = None;
    let mut target: Option<String> = None;
    let mut attestation: Option<PathBuf> = None;
    let mut format = OutputFormat::Json;

    let mut iter = args.iter();
    while let Some(raw) = iter.next() {
        let (flag, inline) = split_opt(raw);
        match flag {
            "-h" | "--help" => {
                if inline.is_some() {
                    return Err(format!("option {flag} takes no value"));
                }
                help = true;
            }
            "--manifest" => {
                reject_dup(&mut seen, "manifest", "--manifest")?;
                manifest = Some(PathBuf::from(take_value("--manifest", inline, &mut iter)?));
            }
            "--ledger" => {
                reject_dup(&mut seen, "ledger", "--ledger")?;
                ledger = Some(PathBuf::from(take_value("--ledger", inline, &mut iter)?));
            }
            "--target" => {
                reject_dup(&mut seen, "target", "--target")?;
                let v = take_value("--target", inline, &mut iter)?;
                if !is_valid_unit_name(v) {
                    return Err(format!(
                        "invalid --target {v:?}; must match ^[a-z0-9][a-z0-9-]*$"
                    ));
                }
                target = Some(v.to_string());
            }
            "--attestation" => {
                reject_dup(&mut seen, "attestation", "--attestation")?;
                attestation = Some(PathBuf::from(take_value(
                    "--attestation",
                    inline,
                    &mut iter,
                )?));
            }
            "--format" => {
                reject_dup(&mut seen, "format", "--format")?;
                format = parse_format(take_value("--format", inline, &mut iter)?)?;
            }
            other if other.starts_with('-') => {
                return Err(format!("unknown option {other:?}\n{HOST_CHECK_USAGE}"));
            }
            positional => {
                return Err(format!(
                    "unexpected positional argument {positional:?}\n{HOST_CHECK_USAGE}"
                ));
            }
        }
    }

    if help {
        return Ok(Command::Help(HOST_CHECK_USAGE.to_string()));
    }

    let Some(manifest) = manifest else {
        return Err(format!(
            "missing required option --manifest\n{HOST_CHECK_USAGE}"
        ));
    };

    Ok(Command::HostCheck(HostCheckArgs {
        manifest,
        ledger,
        target,
        attestation,
        format,
    }))
}

fn parse_host_plan(args: &[String]) -> Result<Command, String> {
    let mut seen = BTreeSet::new();
    let mut help = false;
    let mut manifest: Option<PathBuf> = None;
    let mut previous: Option<PathBuf> = None;
    let mut ledger: Option<PathBuf> = None;
    let mut target: Option<String> = None;
    let mut attestation: Option<PathBuf> = None;
    let mut rollback = false;
    let mut format = OutputFormat::Json;

    let mut iter = args.iter();
    while let Some(raw) = iter.next() {
        let (flag, inline) = split_opt(raw);
        match flag {
            "-h" | "--help" => {
                if inline.is_some() {
                    return Err(format!("option {flag} takes no value"));
                }
                help = true;
            }
            "--manifest" => {
                reject_dup(&mut seen, "manifest", "--manifest")?;
                manifest = Some(PathBuf::from(take_value("--manifest", inline, &mut iter)?));
            }
            "--previous" => {
                reject_dup(&mut seen, "previous", "--previous")?;
                previous = Some(PathBuf::from(take_value("--previous", inline, &mut iter)?));
            }
            "--ledger" => {
                reject_dup(&mut seen, "ledger", "--ledger")?;
                ledger = Some(PathBuf::from(take_value("--ledger", inline, &mut iter)?));
            }
            "--target" => {
                reject_dup(&mut seen, "target", "--target")?;
                let v = take_value("--target", inline, &mut iter)?;
                if !is_valid_unit_name(v) {
                    return Err(format!(
                        "invalid --target {v:?}; must match ^[a-z0-9][a-z0-9-]*$"
                    ));
                }
                target = Some(v.to_string());
            }
            "--attestation" => {
                reject_dup(&mut seen, "attestation", "--attestation")?;
                attestation = Some(PathBuf::from(take_value(
                    "--attestation",
                    inline,
                    &mut iter,
                )?));
            }
            "--rollback" => {
                if inline.is_some() {
                    return Err("--rollback takes no value".to_string());
                }
                reject_dup(&mut seen, "rollback", "--rollback")?;
                rollback = true;
            }
            "--format" => {
                reject_dup(&mut seen, "format", "--format")?;
                format = parse_format(take_value("--format", inline, &mut iter)?)?;
            }
            other if other.starts_with('-') => {
                return Err(format!("unknown option {other:?}\n{HOST_PLAN_USAGE}"));
            }
            positional => {
                return Err(format!(
                    "unexpected positional argument {positional:?}\n{HOST_PLAN_USAGE}"
                ));
            }
        }
    }

    if help {
        return Ok(Command::Help(HOST_PLAN_USAGE.to_string()));
    }

    let Some(manifest) = manifest else {
        return Err(format!(
            "missing required option --manifest\n{HOST_PLAN_USAGE}"
        ));
    };
    if rollback && previous.is_some() {
        return Err("--rollback cannot be combined with --previous".to_string());
    }
    if rollback && attestation.is_some() {
        return Err("--rollback cannot be combined with --attestation".to_string());
    }

    Ok(Command::HostPlan(HostPlanArgs {
        manifest,
        previous,
        ledger,
        target,
        attestation,
        rollback,
        format,
    }))
}

fn parse_host_diff(args: &[String]) -> Result<Command, String> {
    let mut seen = BTreeSet::new();
    let mut help = false;
    let mut from: Option<PathBuf> = None;
    let mut to: Option<PathBuf> = None;
    let mut format = OutputFormat::Json;

    let mut iter = args.iter();
    while let Some(raw) = iter.next() {
        let (flag, inline) = split_opt(raw);
        match flag {
            "-h" | "--help" => {
                if inline.is_some() {
                    return Err(format!("option {flag} takes no value"));
                }
                help = true;
            }
            "--from" => {
                reject_dup(&mut seen, "from", "--from")?;
                from = Some(PathBuf::from(take_value("--from", inline, &mut iter)?));
            }
            "--to" => {
                reject_dup(&mut seen, "to", "--to")?;
                to = Some(PathBuf::from(take_value("--to", inline, &mut iter)?));
            }
            "--format" => {
                reject_dup(&mut seen, "format", "--format")?;
                format = parse_format(take_value("--format", inline, &mut iter)?)?;
            }
            other if other.starts_with('-') => {
                return Err(format!("unknown option {other:?}\n{HOST_DIFF_USAGE}"));
            }
            positional => {
                return Err(format!(
                    "unexpected positional argument {positional:?}\n{HOST_DIFF_USAGE}"
                ));
            }
        }
    }

    if help {
        return Ok(Command::Help(HOST_DIFF_USAGE.to_string()));
    }

    let Some(from) = from else {
        return Err(format!("missing required option --from\n{HOST_DIFF_USAGE}"));
    };
    let Some(to) = to else {
        return Err(format!("missing required option --to\n{HOST_DIFF_USAGE}"));
    };

    Ok(Command::HostDiff(HostDiffArgs { from, to, format }))
}

fn read_text_file(path: &Path, label: &str) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("failed to read {label} {}: {e}", path.display()))
}

fn print_refusals(label: &str, refusals: &[RefusalReason], format: OutputFormat) {
    match format {
        OutputFormat::Json => {
            let payload = serde_json::json!({
                "ok": false,
                "label": label,
                "refusals": refusals.iter().map(RefusalReason::to_json).collect::<Vec<_>>(),
            });
            println!(
                "{}",
                serde_json::to_string_pretty(&payload).expect("refusal json")
            );
        }
        OutputFormat::Text => {
            println!("{label}: REFUSED");
            for r in refusals {
                println!("  - [{}] {r}", r.code());
            }
        }
    }
}

fn run_host_check(args: HostCheckArgs) -> i32 {
    let manifest_raw = match read_text_file(&args.manifest, "manifest") {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: {e}");
            return EXIT_INVALID;
        }
    };
    let manifest = match HostManifest::from_json_str(&manifest_raw) {
        Ok(m) => m,
        Err(refusals) => {
            print_refusals("host check", &refusals, args.format);
            return EXIT_BLOCKED;
        }
    };

    let ledger = match &args.ledger {
        Some(path) => {
            let raw = match read_text_file(path, "ledger") {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("error: {e}");
                    return EXIT_INVALID;
                }
            };
            match GenerationLedger::from_jsonl_str(&raw) {
                Ok(l) => l,
                Err(refusals) => {
                    print_refusals("host check", &refusals, args.format);
                    return EXIT_BLOCKED;
                }
            }
        }
        None => GenerationLedger::new(),
    };

    let attestation = match &args.attestation {
        Some(path) => match read_text_file(path, "attestation") {
            Ok(s) => Some(s),
            Err(e) => {
                eprintln!("error: {e}");
                return EXIT_INVALID;
            }
        },
        None => None,
    };

    let mut refusals = Vec::new();
    if let Some(req) = &args.target
        && !manifest.targets.iter().any(|t| t == req)
    {
        refusals.push(RefusalReason::TargetNotInManifest {
            requested: req.clone(),
            allowed: manifest.targets.clone(),
        });
    }
    if let Err(mut errs) = ledger.verify_integrity(Some(&manifest.unit)) {
        refusals.append(&mut errs);
    }
    if let Err(r) = check_release_claim(&manifest, attestation.as_deref()) {
        refusals.push(r);
    }

    let ok = refusals.is_empty();
    match args.format {
        OutputFormat::Json => {
            let payload = serde_json::json!({
                "ok": ok,
                "unit": manifest.unit,
                "class": manifest.host_class.as_str(),
                "activationSupported": manifest.host_class.is_host_activatable(),
                "ledger": ledger.summary_json(&manifest.unit),
                "refusals": refusals.iter().map(RefusalReason::to_json).collect::<Vec<_>>(),
            });
            println!(
                "{}",
                serde_json::to_string_pretty(&payload).expect("host check json")
            );
        }
        OutputFormat::Text => {
            println!(
                "host check {}: class={} ok={} activation_supported={}",
                manifest.unit,
                manifest.host_class,
                ok,
                manifest.host_class.is_host_activatable()
            );
            for r in &refusals {
                println!("  - [{}] {r}", r.code());
            }
        }
    }

    if ok { EXIT_OK } else { EXIT_BLOCKED }
}

fn run_host_plan(args: HostPlanArgs) -> i32 {
    let manifest_raw = match read_text_file(&args.manifest, "manifest") {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: {e}");
            return EXIT_INVALID;
        }
    };
    let manifest = match HostManifest::from_json_str(&manifest_raw) {
        Ok(m) => m,
        Err(refusals) => {
            print_refusals("host plan", &refusals, args.format);
            return EXIT_BLOCKED;
        }
    };

    let previous = match &args.previous {
        Some(path) => {
            let raw = match read_text_file(path, "previous manifest") {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("error: {e}");
                    return EXIT_INVALID;
                }
            };
            match HostManifest::from_json_str(&raw) {
                Ok(m) => Some(m),
                Err(refusals) => {
                    print_refusals("host plan (previous)", &refusals, args.format);
                    return EXIT_BLOCKED;
                }
            }
        }
        None => None,
    };

    let ledger = match &args.ledger {
        Some(path) => {
            let raw = match read_text_file(path, "ledger") {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("error: {e}");
                    return EXIT_INVALID;
                }
            };
            match GenerationLedger::from_jsonl_str(&raw) {
                Ok(l) => l,
                Err(refusals) => {
                    print_refusals("host plan", &refusals, args.format);
                    return EXIT_BLOCKED;
                }
            }
        }
        None => GenerationLedger::new(),
    };

    let attestation = match &args.attestation {
        Some(path) => match read_text_file(path, "attestation") {
            Ok(s) => Some(s),
            Err(e) => {
                eprintln!("error: {e}");
                return EXIT_INVALID;
            }
        },
        None => None,
    };

    let plan_out = if args.rollback {
        plan_host_rollback(&manifest, &ledger, args.target.as_deref())
    } else {
        plan_host_deploy(
            &manifest,
            &ledger,
            previous.as_ref(),
            attestation.as_deref(),
            args.target.as_deref(),
        )
    };

    match args.format {
        OutputFormat::Json => {
            println!(
                "{}",
                serde_json::to_string_pretty(&plan_out.to_json()).expect("host plan json")
            );
        }
        OutputFormat::Text => {
            print!("{}", plan_out.format_text());
        }
    }

    if plan_out.allowed {
        EXIT_OK
    } else {
        EXIT_BLOCKED
    }
}

fn run_host_diff(args: HostDiffArgs) -> i32 {
    let from_raw = match read_text_file(&args.from, "from manifest") {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: {e}");
            return EXIT_INVALID;
        }
    };
    let to_raw = match read_text_file(&args.to, "to manifest") {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: {e}");
            return EXIT_INVALID;
        }
    };
    let from_manifest = match HostManifest::from_json_str(&from_raw) {
        Ok(m) => m,
        Err(refusals) => {
            print_refusals("host diff (from)", &refusals, args.format);
            return EXIT_BLOCKED;
        }
    };
    let to_manifest = match HostManifest::from_json_str(&to_raw) {
        Ok(m) => m,
        Err(refusals) => {
            print_refusals("host diff (to)", &refusals, args.format);
            return EXIT_BLOCKED;
        }
    };

    let diff = diff_manifests(&from_manifest, &to_manifest);
    match args.format {
        OutputFormat::Json => {
            println!(
                "{}",
                serde_json::to_string_pretty(&diff.to_json()).expect("host diff json")
            );
        }
        OutputFormat::Text => {
            print!("{}", diff.format_text());
        }
    }
    EXIT_OK
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn s(args: &[&str]) -> Vec<String> {
        args.iter().map(|a| a.to_string()).collect()
    }

    const SHA: &str = "d11a847846300854ebb922824b6f9f4277833e30";

    #[test]
    fn parses_space_and_equals_forms_identically() {
        let a = parse(&s(&[
            "plan",
            "--sha",
            SHA,
            "--repo",
            "/r",
            "--units",
            "a,b",
            "--format",
            "text",
            "--explain",
        ]))
        .unwrap();
        let b = parse(&s(&[
            "plan",
            &format!("--sha={SHA}"),
            "--repo=/r",
            "--units=a,b",
            "--format=text",
            "--explain",
        ]))
        .unwrap();
        assert_eq!(a, b);
    }

    /// Oracle: #3352 strict argument contract — host verbs parse space and equals identically.
    #[test]
    fn parses_host_space_and_equals_forms_identically() {
        let a = parse(&s(&[
            "host",
            "plan",
            "--manifest",
            "/m.json",
            "--ledger",
            "/l.jsonl",
            "--target",
            "laptop",
            "--rollback",
            "--format",
            "text",
        ]))
        .unwrap();
        let b = parse(&s(&[
            "host",
            "plan",
            "--manifest=/m.json",
            "--ledger=/l.jsonl",
            "--target=laptop",
            "--rollback",
            "--format=text",
        ]))
        .unwrap();
        assert_eq!(a, b);

        let d1 = parse(&s(&[
            "host", "diff", "--from", "/a.json", "--to", "/b.json",
        ]))
        .unwrap();
        let d2 = parse(&s(&["host", "diff", "--from=/a.json", "--to=/b.json"])).unwrap();
        assert_eq!(d1, d2);
    }

    #[test]
    fn rejects_strict_argument_violations() {
        assert!(parse(&s(&[])).is_err());
        assert!(parse(&s(&["plan"])).is_err());
        assert!(parse(&s(&["plan", "--sha", "HEAD"])).is_err());
        assert!(parse(&s(&["plan", "--sha", "abcd"])).is_err());
        assert!(parse(&s(&["plan", "--sha", SHA, "--bogus"])).is_err());
        assert!(parse(&s(&["plan", "--sha", SHA, "extra"])).is_err());
        assert!(parse(&s(&["plan", "--sha", SHA, "--no-dependents"])).is_err());
        assert!(parse(&s(&["plan", "--sha", SHA, "--sha", SHA])).is_err());
        assert!(parse(&s(&["plan", "--sha", SHA, "--format", "yaml"])).is_err());
        assert!(parse(&s(&["plan", "--sha", SHA, "--units", "a,"])).is_err());
        assert!(parse(&s(&["plan", "--sha", SHA, "--force=true"])).is_err());
        assert!(parse(&s(&["registry"])).is_err());
        assert!(parse(&s(&["registry", "check", "--bogus"])).is_err());
        assert!(parse(&s(&["host"])).is_err());
        assert!(parse(&s(&["host", "apply"])).is_err());
        assert!(parse(&s(&["host", "check"])).is_err());
        assert!(
            parse(&s(&[
                "host",
                "check",
                "--manifest",
                "/m",
                "--target",
                "-bad"
            ]))
            .is_err()
        );
        assert!(parse(&s(&["host", "plan", "--manifest", "/m", "--rollback=true"])).is_err());
        assert!(
            parse(&s(&[
                "host",
                "plan",
                "--manifest",
                "/m",
                "--previous",
                "/p",
                "--rollback"
            ]))
            .is_err()
        );
        assert!(parse(&s(&["host", "diff", "--from", "/a"])).is_err());
    }

    /// Oracle: #3352 strict argument contract — --help followed by bogus/trailing args exits 2.
    #[test]
    fn help_with_trailing_or_bogus_args_exits_usage() {
        let valid_help = [
            vec!["--help"],
            vec!["-h"],
            vec!["plan", "--help"],
            vec!["registry", "--help"],
            vec!["registry", "check", "--help"],
            vec!["host", "--help"],
            vec!["host", "check", "--help"],
            vec!["host", "plan", "--help"],
            vec!["host", "diff", "--help"],
        ];
        for argv in valid_help {
            assert_eq!(run(&s(&argv)), EXIT_OK, "expected exit 0 for {argv:?}");
        }

        let invalid_help = [
            vec!["--help", "--bogus"],
            vec!["-h", "extra"],
            vec!["plan", "--help", "--bogus"],
            vec!["plan", "--help", "extra"],
            vec!["registry", "--help", "--bogus"],
            vec!["registry", "check", "--help", "--bogus"],
            vec!["host", "--help", "--bogus"],
            vec!["host", "check", "--help", "--bogus"],
            vec!["host", "plan", "--help", "--bogus"],
            vec!["host", "diff", "--help", "--bogus"],
        ];
        for argv in invalid_help {
            assert_eq!(run(&s(&argv)), EXIT_USAGE, "expected exit 2 for {argv:?}");
        }
    }

    proptest! {
        /// Oracle: declaration table — any unknown flag token always fails parsing.
        #[test]
        fn unknown_flag_always_rejected(tok in "--unknown-[a-z0-9]{1,8}") {
            let res = parse(&s(&["plan", "--sha", SHA, &tok]));
            prop_assert!(res.is_err());
            let host_res = parse(&s(&["host", "check", "--manifest", "/m", &tok]));
            prop_assert!(host_res.is_err());
        }
    }
}
