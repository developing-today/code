//! `fleet deploy` CLI handler: `plan` and `registry check`.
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
//!
//! Exit codes:
//! - 0: success
//! - 2: usage error (before any IO)
//! - 3: plan contains `blocked` or `promote_allowed == false` (plan still printed)
//! - 4: invalid registry/records, unreadable git snapshot, or registry coverage gap

use fleet_units::coverage::{check_registry, format_check_text};
use fleet_units::git::{check_ancestry, load_snapshot, read_blob_from_snapshot, resolve_head_sha};
use fleet_units::hash::sha256_hex;
use fleet_units::model::{Records, Registry};
use fleet_units::planner::{PlanOptions, format_plan_text, plan};
use fleet_units::snapshot::validate_immutable_sha;
use fleet_units::validate::is_valid_unit_id;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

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

pub fn run(args: &[String]) -> i32 {
    match parse(args) {
        Ok(Command::Help(text)) => {
            println!("{text}");
            EXIT_OK
        }
        Ok(Command::Plan(p)) => run_plan(p),
        Ok(Command::RegistryCheck(rc)) => run_registry_check(rc),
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
            "missing deploy subcommand (expected plan or registry)\n{PLAN_USAGE}"
        ));
    };
    match sub.as_str() {
        "-h" | "--help" => Ok(Command::Help(format!(
            "{PLAN_USAGE}\n\n{REGISTRY_CHECK_USAGE}"
        ))),
        "plan" => parse_plan(&args[1..]),
        "registry" => {
            let Some(verb) = args.get(1) else {
                return Err(format!(
                    "missing registry subcommand (expected check)\n{REGISTRY_CHECK_USAGE}"
                ));
            };
            match verb.as_str() {
                "-h" | "--help" => Ok(Command::Help(REGISTRY_CHECK_USAGE.to_string())),
                "check" => parse_registry_check(&args[2..]),
                other => Err(format!(
                    "unknown deploy registry subcommand {other:?}\n{REGISTRY_CHECK_USAGE}"
                )),
            }
        }
        other => Err(format!(
            "unknown deploy subcommand {other:?} (expected plan or registry)"
        )),
    }
}

fn parse_plan(args: &[String]) -> Result<Command, String> {
    let mut seen = BTreeSet::new();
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
                return Ok(Command::Help(PLAN_USAGE.to_string()));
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
                return Ok(Command::Help(REGISTRY_CHECK_USAGE.to_string()));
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
    }

    proptest! {
        /// Oracle: declaration table — any unknown flag token always fails parsing.
        #[test]
        fn unknown_flag_always_rejected(tok in "--unknown-[a-z0-9]{1,8}") {
            let res = parse(&s(&["plan", "--sha", SHA, &tok]));
            prop_assert!(res.is_err());
        }
    }
}
