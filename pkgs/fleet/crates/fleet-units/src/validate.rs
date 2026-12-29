//! Registry validator and canonical topological sorter.
//!
//! Enforces:
//! - `schema == "deploy-units/v1"` and `map_version >= 1`.
//! - Every unit ID matches `^[a-z0-9][a-z0-9-]*$` and is unique.
//! - Exclusion IDs match unit ID syntax, are unique, and do not duplicate active unit IDs.
//! - Every glob in defaults, shared, units, exclusions, and classified_paths compiles.
//! - Every `depends_on` target resolves to an active unit ID.
//! - Every `uses_shared` target resolves to a key in `registry.shared`.
//! - Non-`record-only` units declare at least one `paths` glob.
//! - Dependency graph is acyclic (3-color DFS naming the cycle path).
//!
//! Oracle: `validator-rejects` and `topological-order` in `tests/planner_properties.rs`.

use crate::glob::Glob;
use crate::model::{REGISTRY_SCHEMA, Registry, UnitKind};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationError {
    pub code: &'static str,
    pub message: String,
}

impl ValidationError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}", self.code, self.message)
    }
}

/// Result of a valid registry check: canonical topological order (deps first).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedRegistry {
    pub topo_order: Vec<String>,
}

/// Validate a unit ID against `^[a-z0-9][a-z0-9-]*$`.
pub fn is_valid_unit_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    let first_ok = bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit();
    first_ok
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
}

/// Validate the full registry, returning all errors found (sorted deterministically)
/// or the canonical topological unit order (dependencies first, lexicographic tie-break).
pub fn validate_registry(registry: &Registry) -> Result<ValidatedRegistry, Vec<ValidationError>> {
    let mut errors = Vec::new();

    if registry.schema != REGISTRY_SCHEMA {
        errors.push(ValidationError::new(
            "bad-schema",
            format!(
                "expected schema {REGISTRY_SCHEMA:?}, found {:?}",
                registry.schema
            ),
        ));
    }
    if registry.map_version == 0 {
        errors.push(ValidationError::new(
            "bad-map-version",
            "map_version must be >= 1",
        ));
    }

    let check_glob = |ctx: &str, pat: &str, errs: &mut Vec<ValidationError>| {
        if let Err(e) = Glob::compile(pat) {
            errs.push(ValidationError::new("invalid-glob", format!("{ctx}: {e}")));
        }
    };

    for g in &registry.defaults.ignored_globs {
        check_glob("defaults.ignored_globs", g, &mut errors);
    }
    for g in &registry.defaults.bot_globs {
        check_glob("defaults.bot_globs", g, &mut errors);
    }
    for g in &registry.defaults.mirror_files {
        check_glob("defaults.mirror_files", g, &mut errors);
    }

    for (name, sset) in &registry.shared {
        if name.is_empty() {
            errors.push(ValidationError::new(
                "invalid-shared",
                "shared set name cannot be empty",
            ));
        }
        if sset.globs.is_empty() {
            errors.push(ValidationError::new(
                "empty-shared",
                format!("shared set {name:?} has no globs"),
            ));
        }
        for g in &sset.globs {
            check_glob(&format!("shared.{name}.globs"), g, &mut errors);
        }
    }

    let mut active_ids: BTreeSet<&str> = BTreeSet::new();
    for unit in &registry.units {
        if !is_valid_unit_id(&unit.id) {
            errors.push(ValidationError::new(
                "invalid-unit-id",
                format!("unit id {:?} must match ^[a-z0-9][a-z0-9-]*$", unit.id),
            ));
        }
        if !active_ids.insert(unit.id.as_str()) {
            errors.push(ValidationError::new(
                "duplicate-unit-id",
                format!("duplicate unit id {:?}", unit.id),
            ));
        }
        if unit.owner.trim().is_empty() {
            errors.push(ValidationError::new(
                "empty-owner",
                format!("unit {:?} has empty owner", unit.id),
            ));
        }
        if unit.kind != UnitKind::RecordOnly && unit.paths.is_empty() {
            errors.push(ValidationError::new(
                "empty-paths",
                format!(
                    "non-record-only unit {:?} must declare at least one path glob",
                    unit.id
                ),
            ));
        }
        for g in &unit.paths {
            check_glob(&format!("unit.{}.paths", unit.id), g, &mut errors);
        }
        for g in &unit.excludes {
            check_glob(&format!("unit.{}.excludes", unit.id), g, &mut errors);
        }
        for g in &unit.keep_ignored {
            check_glob(&format!("unit.{}.keep_ignored", unit.id), g, &mut errors);
        }
        for g in &unit.mirror_files {
            check_glob(&format!("unit.{}.mirror_files", unit.id), g, &mut errors);
        }
        for g in &unit.lockfiles {
            check_glob(&format!("unit.{}.lockfiles", unit.id), g, &mut errors);
        }
        for g in &unit.tooling {
            check_glob(&format!("unit.{}.tooling", unit.id), g, &mut errors);
        }
        for g in &unit.iac_inputs {
            check_glob(&format!("unit.{}.iac_inputs", unit.id), g, &mut errors);
        }
        for g in &unit.workflows {
            check_glob(&format!("unit.{}.workflows", unit.id), g, &mut errors);
        }
    }

    let mut excl_ids: BTreeSet<&str> = BTreeSet::new();
    for excl in &registry.exclusions {
        if !is_valid_unit_id(&excl.id) {
            errors.push(ValidationError::new(
                "invalid-exclusion-id",
                format!("exclusion id {:?} must match ^[a-z0-9][a-z0-9-]*$", excl.id),
            ));
        }
        if !excl_ids.insert(excl.id.as_str()) {
            errors.push(ValidationError::new(
                "duplicate-exclusion-id",
                format!("duplicate exclusion id {:?}", excl.id),
            ));
        }
        if active_ids.contains(excl.id.as_str()) {
            errors.push(ValidationError::new(
                "exclusion-conflicts-unit",
                format!("id {:?} appears in both units and exclusions", excl.id),
            ));
        }
        for g in &excl.paths {
            check_glob(&format!("exclusion.{}.paths", excl.id), g, &mut errors);
        }
    }

    for (idx, cp) in registry.classified_paths.iter().enumerate() {
        if cp.globs.is_empty() {
            errors.push(ValidationError::new(
                "empty-classified-paths",
                format!("classified_paths[{idx}] has no globs"),
            ));
        }
        for g in &cp.globs {
            check_glob(&format!("classified_paths[{idx}].globs"), g, &mut errors);
        }
    }

    // Resolve references.
    for unit in &registry.units {
        for dep in &unit.depends_on {
            if dep == &unit.id {
                errors.push(ValidationError::new(
                    "dependency-cycle",
                    format!("self-dependency cycle: {} -> {}", unit.id, unit.id),
                ));
            } else if !active_ids.contains(dep.as_str()) {
                errors.push(ValidationError::new(
                    "dangling-dependency",
                    format!("unit {:?} depends_on unknown unit {:?}", unit.id, dep),
                ));
            }
        }
        for sname in &unit.uses_shared {
            if !registry.shared.contains_key(sname) {
                errors.push(ValidationError::new(
                    "dangling-shared",
                    format!("unit {:?} uses_shared unknown set {:?}", unit.id, sname),
                ));
            }
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    // Cycle detection (3-color DFS naming the cycle).
    let deps_by_id: BTreeMap<&str, Vec<&str>> = registry
        .units
        .iter()
        .map(|u| {
            let mut ds: Vec<&str> = u.depends_on.iter().map(String::as_str).collect();
            ds.sort();
            ds.dedup();
            (u.id.as_str(), ds)
        })
        .collect();

    let mut color: BTreeMap<&str, u8> = BTreeMap::new(); // 0=white, 1=gray, 2=black
    let mut stack: Vec<&str> = Vec::new();
    for &id in deps_by_id.keys() {
        if color.get(id).copied().unwrap_or(0) == 0 {
            if let Some(cycle) = dfs_cycle(id, &deps_by_id, &mut color, &mut stack) {
                errors.push(ValidationError::new(
                    "dependency-cycle",
                    format!("dependency cycle detected: {}", cycle.join(" -> ")),
                ));
                return Err(errors);
            }
        }
    }

    // Canonical Kahn topological sort (dependencies first, lexicographic tie-break).
    let mut in_degree: BTreeMap<&str, usize> = BTreeMap::new();
    let mut dependents: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (&id, ds) in &deps_by_id {
        in_degree.insert(id, ds.len());
        dependents.entry(id).or_default();
        for &d in ds {
            dependents.entry(d).or_default().push(id);
        }
    }

    let mut ready: BTreeSet<&str> = in_degree
        .iter()
        .filter(|(_, deg)| **deg == 0)
        .map(|(&id, _)| id)
        .collect();

    let mut topo_order = Vec::with_capacity(deps_by_id.len());
    while let Some(&next) = ready.first() {
        ready.remove(next);
        topo_order.push(next.to_string());
        if let Some(children) = dependents.get(next) {
            for &child in children {
                let deg = in_degree.get_mut(child).unwrap();
                *deg -= 1;
                if *deg == 0 {
                    ready.insert(child);
                }
            }
        }
    }

    debug_assert_eq!(topo_order.len(), deps_by_id.len());
    Ok(ValidatedRegistry { topo_order })
}

fn dfs_cycle<'a>(
    node: &'a str,
    deps_by_id: &BTreeMap<&'a str, Vec<&'a str>>,
    color: &mut BTreeMap<&'a str, u8>,
    stack: &mut Vec<&'a str>,
) -> Option<Vec<&'a str>> {
    color.insert(node, 1);
    stack.push(node);
    if let Some(deps) = deps_by_id.get(node) {
        for &dep in deps {
            match color.get(dep).copied().unwrap_or(0) {
                1 => {
                    let pos = stack.iter().position(|&n| n == dep).unwrap_or(0);
                    let mut cycle = stack[pos..].to_vec();
                    cycle.push(dep);
                    return Some(cycle);
                }
                0 => {
                    if let Some(cycle) = dfs_cycle(dep, deps_by_id, color, stack) {
                        return Some(cycle);
                    }
                }
                _ => {}
            }
        }
    }
    stack.pop();
    color.insert(node, 2);
    None
}
