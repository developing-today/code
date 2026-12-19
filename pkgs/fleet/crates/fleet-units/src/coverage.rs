//! Registry completeness and coverage checker (`deploy-registry-check/v1`).
//!
//! Validates `deploy/units.json` structurally and checks it against an immutable
//! commit snapshot for:
//! - unmapped tracked paths;
//! - uncovered `wrangler.{toml,json,jsonc}` configs;
//! - uncovered `.tf` / `.tofu` IaC files;
//! - uncovered `pkgs/deploy/services.nix` targets (when `services_nix_text` provided);
//! - uncovered `*-deploy.yml` / `*-auto-release.yml` workflows.

use crate::glob::{any_match, compile_all};
use crate::hash::sha256_hex;
use crate::model::{REGISTRY_CHECK_SCHEMA, Registry};
use crate::planner::{MAX_UNMAPPED_PATHS, PathClass, classify_snapshot_paths};
use crate::snapshot::Snapshot;
use crate::validate::validate_registry;
use serde::Serialize;
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RegistryCheckReport {
    pub schema: String,
    pub ok: bool,
    pub map_version: u64,
    pub registry_sha256: String,
    pub registry_source: String,
    pub batch_sha: Option<String>,
    pub unit_count: usize,
    pub exclusion_count: usize,
    pub shared_count: usize,
    pub validation_errors: Vec<String>,
    pub unmapped_paths: Vec<String>,
    pub unmapped_total: usize,
    pub unmapped_digest: String,
    pub uncovered_wrangler_configs: Vec<String>,
    pub uncovered_iac_files: Vec<String>,
    pub uncovered_workflows: Vec<String>,
    pub uncovered_services_nix_targets: Vec<String>,
    pub owned_paths: usize,
    pub classified_paths: usize,
    pub ignored_paths: usize,
    pub mirror_paths: usize,
}

/// Run structural validation and snapshot coverage checks.
pub fn check_registry(
    registry: &Registry,
    registry_sha256: &str,
    registry_source: &str,
    snapshot: Option<&Snapshot>,
    services_nix_text: Option<&str>,
) -> RegistryCheckReport {
    let validation_errors: Vec<String> = match validate_registry(registry) {
        Ok(_) => Vec::new(),
        Err(errs) => errs.into_iter().map(|e| e.to_string()).collect(),
    };

    if !validation_errors.is_empty() || snapshot.is_none() {
        return RegistryCheckReport {
            schema: REGISTRY_CHECK_SCHEMA.to_string(),
            ok: validation_errors.is_empty(),
            map_version: registry.map_version,
            registry_sha256: registry_sha256.to_string(),
            registry_source: registry_source.to_string(),
            batch_sha: snapshot.map(|s| s.commit_sha.clone()),
            unit_count: registry.units.len(),
            exclusion_count: registry.exclusions.len(),
            shared_count: registry.shared.len(),
            validation_errors,
            unmapped_paths: vec![],
            unmapped_total: 0,
            unmapped_digest: sha256_hex(b""),
            uncovered_wrangler_configs: vec![],
            uncovered_iac_files: vec![],
            uncovered_workflows: vec![],
            uncovered_services_nix_targets: vec![],
            owned_paths: 0,
            classified_paths: 0,
            ignored_paths: 0,
            mirror_paths: 0,
        };
    }

    let snap = snapshot.unwrap();
    let (classes, mirror_paths, ignored_paths, unmapped_all) =
        classify_snapshot_paths(registry, snap);
    let owned_paths = classes.values().filter(|c| **c == PathClass::Owned).count();
    let classified_paths = classes
        .values()
        .filter(|c| **c == PathClass::Classified)
        .count();

    let mut unit_path_globs = Vec::new();
    let mut workflow_globs = Vec::new();
    for u in &registry.units {
        unit_path_globs.extend(compile_all(&u.paths).expect("validated"));
        workflow_globs.extend(compile_all(&u.workflows).expect("validated"));
        workflow_globs.extend(compile_all(&u.tooling).expect("validated"));
    }
    for s in registry.shared.values() {
        workflow_globs.extend(compile_all(&s.globs).expect("validated"));
    }
    let mut excl_globs = Vec::new();
    for e in &registry.exclusions {
        excl_globs.extend(compile_all(&e.paths).expect("validated"));
    }

    let mut uncovered_wrangler_configs = Vec::new();
    let mut uncovered_iac_files = Vec::new();
    let mut uncovered_workflows = Vec::new();

    for path in snap.entries.keys() {
        if is_wrangler_config(path)
            && !any_match(&unit_path_globs, path)
            && !any_match(&excl_globs, path)
        {
            uncovered_wrangler_configs.push(path.clone());
        }
        if (path.ends_with(".tf") || path.ends_with(".tofu")) && !any_match(&unit_path_globs, path)
        {
            uncovered_iac_files.push(path.clone());
        }
        if is_deploy_workflow(path)
            && !any_match(&workflow_globs, path)
            && !any_match(&excl_globs, path)
        {
            uncovered_workflows.push(path.clone());
        }
    }

    let uncovered_services_nix_targets = match services_nix_text {
        Some(text) => {
            let expected = parse_services_nix_targets(text);
            let covered: BTreeSet<&str> = registry
                .units
                .iter()
                .filter_map(|u| u.services_nix_target.as_deref())
                .collect();
            expected
                .into_iter()
                .filter(|t| !covered.contains(t.as_str()))
                .collect()
        }
        None => Vec::new(),
    };

    let unmapped_total = unmapped_all.len();
    let unmapped_digest = sha256_hex(unmapped_all.join("\n").as_bytes());
    let mut unmapped_paths = unmapped_all;
    unmapped_paths.truncate(MAX_UNMAPPED_PATHS);

    let ok = validation_errors.is_empty()
        && unmapped_total == 0
        && uncovered_wrangler_configs.is_empty()
        && uncovered_iac_files.is_empty()
        && uncovered_workflows.is_empty()
        && uncovered_services_nix_targets.is_empty();

    RegistryCheckReport {
        schema: REGISTRY_CHECK_SCHEMA.to_string(),
        ok,
        map_version: registry.map_version,
        registry_sha256: registry_sha256.to_string(),
        registry_source: registry_source.to_string(),
        batch_sha: Some(snap.commit_sha.clone()),
        unit_count: registry.units.len(),
        exclusion_count: registry.exclusions.len(),
        shared_count: registry.shared.len(),
        validation_errors,
        unmapped_paths,
        unmapped_total,
        unmapped_digest,
        uncovered_wrangler_configs,
        uncovered_iac_files,
        uncovered_workflows,
        uncovered_services_nix_targets,
        owned_paths,
        classified_paths,
        ignored_paths,
        mirror_paths,
    }
}

fn is_wrangler_config(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    matches!(name, "wrangler.toml" | "wrangler.json" | "wrangler.jsonc")
}

fn is_deploy_workflow(path: &str) -> bool {
    if !path.starts_with(".github/workflows/") {
        return false;
    }
    let name = path.rsplit('/').next().unwrap_or(path);
    if !name.ends_with(".yml") && !name.ends_with(".yaml") {
        return false;
    }
    let stem = name
        .strip_suffix(".yml")
        .or_else(|| name.strip_suffix(".yaml"))
        .unwrap_or(name);
    stem.ends_with("-deploy") || stem.ends_with("-auto-release")
}

/// Extract top-level target names (`  <name> = {`) from `pkgs/deploy/services.nix`.
pub fn parse_services_nix_targets(text: &str) -> Vec<String> {
    let mut targets = Vec::new();
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("  ") else {
            continue;
        };
        if rest.starts_with(' ') || rest.starts_with('#') {
            continue;
        }
        if let Some((name, after)) = rest.split_once(" = {") {
            if after.trim().is_empty()
                && !name.is_empty()
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            {
                targets.push(name.to_string());
            }
        }
    }
    targets.sort();
    targets.dedup();
    targets
}

/// Render a human-readable summary of a [`RegistryCheckReport`].
pub fn format_check_text(report: &RegistryCheckReport) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "deploy-registry-check/v1 ok={} map_version={} units={} shared={} exclusions={}\n",
        report.ok,
        report.map_version,
        report.unit_count,
        report.shared_count,
        report.exclusion_count
    ));
    out.push_str(&format!(
        "paths: owned={} classified={} ignored={} mirror={} unmapped={}\n",
        report.owned_paths,
        report.classified_paths,
        report.ignored_paths,
        report.mirror_paths,
        report.unmapped_total
    ));
    for e in &report.validation_errors {
        out.push_str(&format!("ERROR: {e}\n"));
    }
    for p in &report.unmapped_paths {
        out.push_str(&format!("UNMAPPED: {p}\n"));
    }
    for w in &report.uncovered_wrangler_configs {
        out.push_str(&format!("UNCOVERED_WRANGLER: {w}\n"));
    }
    for t in &report.uncovered_iac_files {
        out.push_str(&format!("UNCOVERED_IAC: {t}\n"));
    }
    for wf in &report.uncovered_workflows {
        out.push_str(&format!("UNCOVERED_WORKFLOW: {wf}\n"));
    }
    for s in &report.uncovered_services_nix_targets {
        out.push_str(&format!("UNCOVERED_SERVICES_NIX: {s}\n"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_services_nix_targets() {
        let sample =
            "{\n  queue-broker = {\n    ports = [ 4801 ];\n  };\n  pm-tunnel = {\n  };\n}\n";
        assert_eq!(
            parse_services_nix_targets(sample),
            vec!["pm-tunnel", "queue-broker"]
        );
    }
}
