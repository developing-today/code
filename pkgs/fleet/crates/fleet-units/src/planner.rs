//! Pure affected-unit planner (`deploy-plan/v1`).
//!
//! No filesystem, env, time, or process IO lives in this module. Given a
//! validated [`Registry`], an immutable batch [`Snapshot`], per-unit
//! [`Records`], and [`PlanOptions`], [`plan`] produces a deterministic,
//! byte-stable [`Plan`] using `BTreeMap` / `BTreeSet` everywhere.
//!
//! Key invariants (enforced by PBTs in `tests/planner_properties.rs`):
//! - Each unit is compared to its own `last_released.input_hash` (never just
//!   previous commit/batch). Fallback recomputes the hash at `last_released.sha`
//!   when the base snapshot is supplied.
//! - Unmapped changed paths are NEVER silently skipped: they either select
//!   nearest-owner/all units with status `unmapped-conservative` or set
//!   `promote_allowed = false` and emit a `blockers` entry (exit 3).
//! - Summary fields partition `units.len()`:
//!   `selected + unchanged + blocked + unmapped + excluded == units.len()`.
//! - `plan_digest` excludes `batch_sha`, `batch_tree`, `fleet_version` so
//!   no-op/mirror-only commits keep identical digests.

use crate::glob::{any_match, compile_all};
use crate::hash::{UnitHashes, compute_all_hashes, sha256_hex};
use crate::model::{
    ArtifactSpec, AttemptOutcome, BuildSpec, DestinationSpec, HASH_ALGO, PLAN_SCHEMA, Records,
    Registry, SharedAffects, TestSpec, Unit, UnitKind, UnmappedPolicy, UnmappedScope, VerifySpec,
    normalize_hash,
};
use crate::snapshot::Snapshot;
use crate::validate::{ValidationError, validate_registry};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_REASON_PATHS: usize = 20;
pub const MAX_UNMAPPED_PATHS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AncestryState {
    Ahead,
    Behind,
    Diverged,
    Unknown,
}

/// Optional inputs to [`plan`] beyond `(registry, snapshot, records)`.
#[derive(Debug, Clone, Default)]
pub struct PlanOptions {
    pub registry_sha256: String,
    pub registry_source: String,
    pub fleet_version: String,
    /// Optional requested unit scope filter (`--units`). Empty = all units.
    pub requested_units: Option<BTreeSet<String>>,
    /// If true (requires `requested_units`), dependents are not added to `requested`.
    pub no_dependents: bool,
    /// If true, turns `unchanged` requested units into `select` with reason `forced`.
    pub force: bool,
    /// Optional previous batch snapshot used to determine which unmapped paths
    /// changed and whether the batch is `bot_only`.
    pub base_batch_snapshot: Option<Snapshot>,
    /// Optional map of `commit_sha -> Snapshot` for fallback recompute-at-sha
    /// when a unit record has no stored `input_hash` or has a mismatched
    /// `hash_algo` / `map_version`.
    pub baseline_snapshots: BTreeMap<String, Snapshot>,
    /// Optional ancestry classifications computed by the git adapter.
    pub ancestry: BTreeMap<String, AncestryState>,
}

/// Classification of a single tracked path in the snapshot (total, mutually exclusive).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PathClass {
    Mirror,
    Ignored,
    Owned,
    Classified,
    Unmapped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Plan {
    pub schema: String,
    pub batch_sha: String,
    pub batch_tree: String,
    pub map_version: u64,
    pub hash_algo: String,
    pub registry_sha256: String,
    pub registry_source: String,
    pub fleet_version: String,
    pub plan_digest: String,
    pub promote_allowed: bool,
    pub nondeployable: bool,
    pub blockers: Vec<Blocker>,
    pub summary: PlanSummary,
    pub order: Vec<String>,
    pub units: Vec<PlannedUnit>,
    pub shared_gates: Vec<SharedGate>,
    pub unmapped_paths: Vec<String>,
    pub unmapped_total: usize,
    pub unmapped_digest: String,
    pub ignored_paths: usize,
    pub mirror_paths: usize,
    pub bot_only: bool,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlanSummary {
    pub selected: usize,
    pub carry_forward: usize,
    pub unchanged: usize,
    pub blocked: usize,
    pub unmapped: usize,
    pub excluded: usize,
    pub no_baseline: usize,
    pub requested: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum UnitStatus {
    Select,
    CarryForward,
    Unchanged,
    UnmappedConservative,
    Blocked,
    Excluded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReasonKind {
    Direct,
    Lockfile,
    Tooling,
    Iac,
    Shared,
    Symlink,
    Dependency,
    NoBaseline,
    CarryForward,
    Unmapped,
    Forced,
    EqualsLastReleased,
    StaleBatch,
    EmptyInputs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Reason {
    pub kind: ReasonKind,
    pub detail: String,
    pub paths: Vec<String>,
    pub paths_total: usize,
    pub via_unit: Option<String>,
    pub shared_set: Option<String>,
}

impl Reason {
    fn new(
        kind: ReasonKind,
        detail: impl Into<String>,
        mut all_paths: Vec<String>,
        via_unit: Option<String>,
        shared_set: Option<String>,
    ) -> Self {
        all_paths.sort();
        all_paths.dedup();
        let total = all_paths.len();
        all_paths.truncate(MAX_REASON_PATHS);
        Self {
            kind,
            detail: detail.into(),
            paths: all_paths,
            paths_total: total,
            via_unit,
            shared_set,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BaseRef {
    pub sha: String,
    pub input_hash: Option<String>,
    pub tag: Option<String>,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlannedUnit {
    pub id: String,
    pub kind: UnitKind,
    pub status: UnitStatus,
    pub requested: bool,
    pub first_run: bool,
    pub retry_same_inputs: bool,
    pub reasons: Vec<Reason>,
    pub input_hash: String,
    pub own_hash: String,
    pub base: Option<BaseRef>,
    pub requires: Vec<String>,
    pub blocked_by: Vec<String>,
    pub retry_of_failed: Vec<String>,
    pub tag_prefix: String,
    pub destination: DestinationSpec,
    pub build: BuildSpec,
    pub test: TestSpec,
    pub artifact: ArtifactSpec,
    pub verify: VerifySpec,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SharedGate {
    pub name: String,
    pub explain: String,
    pub affects_kind: String,
    pub changed_paths: Vec<String>,
    pub affects: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Blocker {
    pub kind: String,
    pub detail: String,
    pub paths: Vec<String>,
    pub total: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    pub code: String,
    pub severity: String,
    pub detail: String,
}

/// Pure planning entry point. Validates `registry` first.
pub fn plan(
    registry: &Registry,
    snapshot: &Snapshot,
    records: &Records,
    options: &PlanOptions,
) -> Result<Plan, Vec<ValidationError>> {
    let validated = validate_registry(registry)?;
    let topo_order = validated.topo_order;
    let unit_by_id: BTreeMap<&str, &Unit> =
        registry.units.iter().map(|u| (u.id.as_str(), u)).collect();

    let (hashes, _stats) = compute_all_hashes(registry, snapshot, &topo_order);
    let (path_classes, mirror_count, ignored_count, unmapped_all) =
        classify_snapshot_paths(registry, snapshot);

    let mut diagnostics = Vec::new();
    let mut blockers = Vec::new();

    if options.registry_source == "file" {
        diagnostics.push(Diagnostic {
            code: "registry-source-file".to_string(),
            severity: "info".to_string(),
            detail: "registry loaded from filesystem override rather than commit snapshot"
                .to_string(),
        });
    }

    // Determine which unmapped paths changed (all unmapped if no base_batch_snapshot).
    let changed_unmapped: Vec<String> = match &options.base_batch_snapshot {
        Some(base) => unmapped_all
            .iter()
            .filter(|p| snapshot.entries.get(*p) != base.entries.get(*p))
            .cloned()
            .collect(),
        None => unmapped_all.clone(),
    };

    // Determine bot_only strictly from tree diff vs base_batch_snapshot (never commit author).
    let bot_only = match &options.base_batch_snapshot {
        Some(base) => {
            let mut changed_any = false;
            let mut non_bot_changed = false;
            let all_keys: BTreeSet<&str> = snapshot
                .entries
                .keys()
                .chain(base.entries.keys())
                .map(String::as_str)
                .collect();
            for k in all_keys {
                if snapshot.entries.get(k) != base.entries.get(k) {
                    changed_any = true;
                    match path_classes.get(k).copied().unwrap_or(PathClass::Unmapped) {
                        PathClass::Mirror | PathClass::Ignored => {}
                        _ => {
                            non_bot_changed = true;
                            break;
                        }
                    }
                }
            }
            changed_any && !non_bot_changed
        }
        None => false,
    };

    // Cache recomputed hashes at baseline SHAs (only for SHAs actually present in options).
    let mut baseline_hashes_cache: BTreeMap<String, BTreeMap<String, UnitHashes>> = BTreeMap::new();
    for (bsha, bsnap) in &options.baseline_snapshots {
        let (bh, _) = compute_all_hashes(registry, bsnap, &topo_order);
        baseline_hashes_cache.insert(bsha.clone(), bh);
    }

    // Compute unmapped-conservative target unit set if needed.
    let mut unmapped_targets: BTreeMap<String, Vec<String>> = BTreeMap::new();
    if !changed_unmapped.is_empty() {
        match registry.defaults.unmapped_policy {
            UnmappedPolicy::Block => {
                let mut shown = changed_unmapped.clone();
                shown.truncate(MAX_UNMAPPED_PATHS);
                blockers.push(Blocker {
                    kind: "unmapped".to_string(),
                    detail: format!(
                        "{} unmapped changed path(s) under unmapped_policy=block",
                        changed_unmapped.len()
                    ),
                    paths: shown,
                    total: changed_unmapped.len(),
                });
            }
            UnmappedPolicy::Conservative => {
                for path in &changed_unmapped {
                    let owners = match registry.defaults.unmapped_scope {
                        UnmappedScope::All => active_non_excluded_ids(registry),
                        UnmappedScope::NearestOrAll => {
                            let nearest = nearest_owners(registry, path);
                            if nearest.is_empty() {
                                active_non_excluded_ids(registry)
                            } else {
                                nearest
                            }
                        }
                    };
                    for oid in owners {
                        unmapped_targets.entry(oid).or_default().push(path.clone());
                    }
                }
            }
        }
    }

    // Requested scope expansion.
    let requested_set: BTreeSet<String> = match &options.requested_units {
        None => registry.units.iter().map(|u| u.id.clone()).collect(),
        Some(seed) => {
            if options.no_dependents {
                seed.clone()
            } else {
                expand_dependents(registry, seed)
            }
        }
    };

    // Track per-unit results in topological order so dependents see dep statuses.
    let mut statuses: BTreeMap<String, UnitStatus> = BTreeMap::new();
    let mut has_failed_attempt: BTreeMap<String, bool> = BTreeMap::new();
    let mut shared_gate_changes: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut shared_gate_affects: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut planned_units: Vec<PlannedUnit> = Vec::with_capacity(topo_order.len());

    for uid in &topo_order {
        let unit = unit_by_id[uid.as_str()];
        let uh = &hashes[uid];
        let requested = requested_set.contains(uid);
        let rec = records.units.get(uid);

        for (link, detail) in &uh.dangling_symlinks {
            diagnostics.push(Diagnostic {
                code: "symlink-dangling".to_string(),
                severity: "warning".to_string(),
                detail: format!("{uid}: {link} ({detail})"),
            });
        }

        // Check exclusion via migration.status == "excluded".
        if unit.migration.status == "excluded" {
            statuses.insert(uid.clone(), UnitStatus::Excluded);
            has_failed_attempt.insert(uid.clone(), false);
            planned_units.push(PlannedUnit {
                id: uid.clone(),
                kind: unit.kind,
                status: UnitStatus::Excluded,
                requested,
                first_run: false,
                retry_same_inputs: false,
                reasons: vec![Reason::new(
                    ReasonKind::EqualsLastReleased,
                    unit.migration
                        .exclusion_reason
                        .clone()
                        .unwrap_or_else(|| "excluded by migration status".to_string()),
                    vec![],
                    None,
                    None,
                )],
                input_hash: uh.input_hash.clone(),
                own_hash: uh.own_hash.clone(),
                base: None,
                requires: vec![],
                blocked_by: vec![],
                retry_of_failed: vec![],
                tag_prefix: unit.tags.prefix.clone(),
                destination: unit.destination.clone(),
                build: unit.build.clone(),
                test: unit.test.clone(),
                artifact: unit.artifact.clone(),
                verify: unit.verify.clone(),
            });
            continue;
        }

        let mut reasons: Vec<Reason> = Vec::new();
        let mut first_run = false;
        let mut base_ref: Option<BaseRef> = None;
        let mut base_uh: Option<&UnitHashes> = None;
        let mut changed = false;
        let mut stale_blocked = false;
        let mut empty_inputs_blocked = false;

        if unit.kind != UnitKind::RecordOnly && uh.direct_matched_count == 0 {
            empty_inputs_blocked = true;
            reasons.push(Reason::new(
                ReasonKind::EmptyInputs,
                format!("non-record-only unit {uid} matched zero files"),
                vec![],
                None,
                None,
            ));
            blockers.push(Blocker {
                kind: "empty-inputs".to_string(),
                detail: format!("unit {uid} matched zero files"),
                paths: vec![],
                total: 0,
            });
        }

        // Check stale batch ancestry (defense in depth).
        match options.ancestry.get(uid).copied() {
            Some(AncestryState::Behind) => {
                stale_blocked = true;
                reasons.push(Reason::new(
                    ReasonKind::StaleBatch,
                    format!("last released commit for {uid} is newer than batch_sha"),
                    vec![],
                    None,
                    None,
                ));
                blockers.push(Blocker {
                    kind: "stale-batch".to_string(),
                    detail: format!("unit {uid} batch_sha is behind last_released.sha"),
                    paths: vec![],
                    total: 0,
                });
            }
            Some(AncestryState::Unknown) => {
                diagnostics.push(Diagnostic {
                    code: "ancestry-unknown".to_string(),
                    severity: "info".to_string(),
                    detail: format!("ancestry unknown for unit {uid}"),
                });
            }
            _ => {}
        }

        // Compare unit to its OWN last_released record (never previous commit/batch).
        match rec.and_then(|r| r.last_released.as_ref()) {
            None => {
                first_run = true;
                changed = true;
                reasons.push(Reason::new(
                    ReasonKind::NoBaseline,
                    format!("no last_released record for {uid}"),
                    vec![],
                    None,
                    None,
                ));
            }
            Some(rel) => {
                let algo_ok = rel.hash_algo.as_deref().unwrap_or(HASH_ALGO) == HASH_ALGO;
                let map_ver_ok = rel
                    .map_version
                    .map(|v| v == registry.map_version)
                    .unwrap_or(true);

                if !algo_ok {
                    diagnostics.push(Diagnostic {
                        code: "stale-hash-algo".to_string(),
                        severity: "warning".to_string(),
                        detail: format!(
                            "unit {uid} record hash_algo {:?} != {HASH_ALGO}",
                            rel.hash_algo
                        ),
                    });
                }

                let recomputed = baseline_hashes_cache.get(&rel.sha).and_then(|m| m.get(uid));

                if algo_ok && map_ver_ok && rel.input_hash.is_some() {
                    let rel_hash = normalize_hash(rel.input_hash.as_deref().unwrap());
                    base_ref = Some(BaseRef {
                        sha: rel.sha.clone(),
                        input_hash: Some(rel_hash.to_string()),
                        tag: rel.tag.clone(),
                        source: "stored-hash".to_string(),
                    });
                    base_uh = recomputed;
                    if rel_hash != uh.input_hash {
                        changed = true;
                        let own_same = rel
                            .own_hash
                            .as_deref()
                            .map(|oh| normalize_hash(oh) == uh.own_hash)
                            .unwrap_or(false);
                        if own_same {
                            // Only a dependency changed.
                            add_dep_reasons(unit, &statuses, &mut reasons);
                        } else if let Some(buh) = recomputed {
                            collect_diff_reasons(
                                unit,
                                registry,
                                uh,
                                buh,
                                &mut reasons,
                                &mut shared_gate_changes,
                                &mut shared_gate_affects,
                            );
                        } else {
                            reasons.push(Reason::new(
                                ReasonKind::Direct,
                                match &rel.tag {
                                    Some(t) => format!("input_hash differs from {t}"),
                                    None => format!("input_hash differs from {}", rel.sha),
                                },
                                vec![],
                                None,
                                None,
                            ));
                        }
                    }
                } else if let Some(buh) = recomputed {
                    // Fallback: recompute the exact same hash at last_released.sha.
                    base_ref = Some(BaseRef {
                        sha: rel.sha.clone(),
                        input_hash: Some(buh.input_hash.clone()),
                        tag: rel.tag.clone(),
                        source: "recomputed-at-sha".to_string(),
                    });
                    base_uh = Some(buh);
                    if buh.input_hash != uh.input_hash {
                        changed = true;
                        collect_diff_reasons(
                            unit,
                            registry,
                            uh,
                            buh,
                            &mut reasons,
                            &mut shared_gate_changes,
                            &mut shared_gate_affects,
                        );
                    }
                } else {
                    // Neither usable stored hash nor loadable baseline tree.
                    base_ref = Some(BaseRef {
                        sha: rel.sha.clone(),
                        input_hash: rel
                            .input_hash
                            .as_deref()
                            .map(|h| normalize_hash(h).to_string()),
                        tag: rel.tag.clone(),
                        source: "none".to_string(),
                    });
                    changed = true;
                    diagnostics.push(Diagnostic {
                        code: "baseline-unavailable".to_string(),
                        severity: "warning".to_string(),
                        detail: format!("baseline-unavailable:{} for unit {uid}", rel.sha),
                    });
                    let detail = if !map_ver_ok {
                        "registry-changed-no-baseline-tree"
                    } else if !algo_ok {
                        "stale-hash-algo"
                    } else {
                        "baseline-unavailable"
                    };
                    reasons.push(Reason::new(
                        ReasonKind::NoBaseline,
                        detail,
                        vec![],
                        None,
                        None,
                    ));
                }
            }
        }

        // Propagate dependency reasons if any dependency changed or is blocked.
        let mut sorted_deps: Vec<&str> = unit.depends_on.iter().map(String::as_str).collect();
        sorted_deps.sort();
        sorted_deps.dedup();

        let mut requires: Vec<String> = Vec::new();
        let mut blocked_by: Vec<String> = Vec::new();
        let mut retry_of_failed: Vec<String> = Vec::new();

        for &dep in &sorted_deps {
            let ds = statuses.get(dep).copied().unwrap_or(UnitStatus::Unchanged);
            if matches!(
                ds,
                UnitStatus::Select | UnitStatus::CarryForward | UnitStatus::UnmappedConservative
            ) {
                requires.push(dep.to_string());
                if changed {
                    let already = reasons.iter().any(|r| {
                        r.kind == ReasonKind::Dependency && r.via_unit.as_deref() == Some(dep)
                    });
                    if !already {
                        reasons.push(Reason::new(
                            ReasonKind::Dependency,
                            format!("depends on {dep} which is selected"),
                            vec![],
                            Some(dep.to_string()),
                            None,
                        ));
                    }
                }
            }
            if ds == UnitStatus::Blocked {
                blocked_by.push(dep.to_string());
            }
            if has_failed_attempt.get(dep).copied().unwrap_or(false) {
                retry_of_failed.push(dep.to_string());
            }
        }

        // Carry-forward label when last_attempt failed/skipped AND still differs from last_released.
        let mut retry_same_inputs = false;
        let mut unit_failed_last = false;
        if let Some(att) = rec.and_then(|r| r.last_attempt.as_ref()) {
            let failed_or_skipped = matches!(
                att.outcome,
                AttemptOutcome::Failed | AttemptOutcome::Skipped
            );
            if failed_or_skipped {
                if changed {
                    unit_failed_last = true;
                    if att
                        .input_hash
                        .as_deref()
                        .map(|h| normalize_hash(h) == uh.input_hash)
                        .unwrap_or(false)
                    {
                        retry_same_inputs = true;
                    }
                    let outcome_str = match att.outcome {
                        AttemptOutcome::Failed => "failed",
                        AttemptOutcome::Skipped => "skipped",
                        AttemptOutcome::Released => "released",
                    };
                    let batch_note = att.batch.as_deref().unwrap_or(&att.sha);
                    reasons.push(Reason::new(
                        ReasonKind::CarryForward,
                        format!(
                            "last attempt {outcome_str} on batch {batch_note}; still differs from released"
                        ),
                        vec![],
                        None,
                        None,
                    ));
                } else {
                    diagnostics.push(Diagnostic {
                        code: "superseded-attempt".to_string(),
                        severity: "info".to_string(),
                        detail: format!(
                            "unit {uid} reverted to released inputs, superseding failed/skipped attempt at {}",
                            att.sha
                        ),
                    });
                }
            }
        }
        has_failed_attempt.insert(uid.clone(), unit_failed_last);

        // If a dependency is structurally blocked, this unit is blocked too.
        let dep_blocked = !blocked_by.is_empty();
        if dep_blocked {
            for bdep in &blocked_by {
                reasons.push(Reason::new(
                    ReasonKind::Dependency,
                    format!("blocked by dependency {bdep}"),
                    vec![],
                    Some(bdep.clone()),
                    None,
                ));
            }
        }

        // Apply unmapped-conservative reason if assigned.
        let unmapped_for_unit = unmapped_targets.get(uid).cloned().unwrap_or_default();
        if !unmapped_for_unit.is_empty() {
            reasons.push(Reason::new(
                ReasonKind::Unmapped,
                format!("{} unmapped changed path(s)", unmapped_for_unit.len()),
                unmapped_for_unit.clone(),
                None,
                None,
            ));
        }

        // Determine final unit status.
        let status = if empty_inputs_blocked || stale_blocked || dep_blocked {
            UnitStatus::Blocked
        } else if changed {
            UnitStatus::Select
        } else if !unmapped_for_unit.is_empty() {
            UnitStatus::UnmappedConservative
        } else if options.force && requested {
            reasons.push(Reason::new(
                ReasonKind::Forced,
                "forced by --force flag",
                vec![],
                None,
                None,
            ));
            UnitStatus::Select
        } else {
            let tag_note = base_ref
                .as_ref()
                .and_then(|b| b.tag.as_deref())
                .or_else(|| base_ref.as_ref().map(|b| b.sha.as_str()))
                .unwrap_or("baseline");
            reasons.push(Reason::new(
                ReasonKind::EqualsLastReleased,
                format!("inputs equal {tag_note}"),
                vec![],
                None,
                None,
            ));
            UnitStatus::Unchanged
        };

        // Ensure changed units with zero specific diff reasons (e.g. dep hash moved
        // without base snapshot) still carry a deterministic reason.
        if status == UnitStatus::Select && reasons.is_empty() {
            reasons.push(Reason::new(
                ReasonKind::Direct,
                "inputs differ from last_released baseline",
                vec![],
                None,
                None,
            ));
        }

        // Suppress unused-variable warning if base_uh is only used via recomputed.
        let _ = base_uh;

        reasons.sort_by(|a, b| {
            a.kind
                .cmp(&b.kind)
                .then_with(|| a.detail.cmp(&b.detail))
                .then_with(|| a.via_unit.cmp(&b.via_unit))
                .then_with(|| a.shared_set.cmp(&b.shared_set))
        });

        statuses.insert(uid.clone(), status);
        planned_units.push(PlannedUnit {
            id: uid.clone(),
            kind: unit.kind,
            status,
            requested,
            first_run,
            retry_same_inputs,
            reasons,
            input_hash: uh.input_hash.clone(),
            own_hash: uh.own_hash.clone(),
            base: base_ref,
            requires,
            blocked_by,
            retry_of_failed,
            tag_prefix: unit.tags.prefix.clone(),
            destination: unit.destination.clone(),
            build: unit.build.clone(),
            test: unit.test.clone(),
            artifact: unit.artifact.clone(),
            verify: unit.verify.clone(),
        });
    }

    // Build shared_gates summary sorted by name.
    let shared_gates: Vec<SharedGate> = shared_gate_changes
        .into_iter()
        .map(|(name, changed_paths)| {
            let sset = &registry.shared[&name];
            let affects: Vec<String> = shared_gate_affects
                .get(&name)
                .map(|s| s.iter().cloned().collect())
                .unwrap_or_default();
            SharedGate {
                name,
                explain: sset.explain.clone(),
                affects_kind: match sset.affects {
                    SharedAffects::All => "all".to_string(),
                    SharedAffects::Users => "users".to_string(),
                },
                changed_paths: changed_paths.into_iter().collect(),
                affects,
            }
        })
        .collect();

    // Summary partitions `units.len()` strictly.
    let mut summary = PlanSummary {
        selected: 0,
        carry_forward: 0,
        unchanged: 0,
        blocked: 0,
        unmapped: 0,
        excluded: 0,
        no_baseline: 0,
        requested: 0,
    };
    for pu in &planned_units {
        match pu.status {
            UnitStatus::Select => summary.selected += 1,
            UnitStatus::CarryForward => {
                summary.selected += 1;
            }
            UnitStatus::Unchanged => summary.unchanged += 1,
            UnitStatus::Blocked => summary.blocked += 1,
            UnitStatus::UnmappedConservative => summary.unmapped += 1,
            UnitStatus::Excluded => summary.excluded += 1,
        }
        if pu
            .reasons
            .iter()
            .any(|r| r.kind == ReasonKind::CarryForward)
        {
            summary.carry_forward += 1;
        }
        if pu.first_run {
            summary.no_baseline += 1;
        }
        if pu.requested {
            summary.requested += 1;
        }
    }

    let promote_allowed = blockers.is_empty() && summary.blocked == 0;
    let nondeployable = summary.selected == 0 && summary.unmapped == 0 && blockers.is_empty();

    let unmapped_total = unmapped_all.len();
    let unmapped_digest = sha256_hex(unmapped_all.join("\n").as_bytes());
    let mut unmapped_paths = unmapped_all;
    unmapped_paths.truncate(MAX_UNMAPPED_PATHS);

    diagnostics.sort_by(|a, b| {
        a.code
            .cmp(&b.code)
            .then_with(|| a.severity.cmp(&b.severity))
            .then_with(|| a.detail.cmp(&b.detail))
    });
    blockers.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.detail.cmp(&b.detail)));

    // plan_digest excludes batch_sha, batch_tree, and fleet_version.
    let digest_payload = serde_json::json!({
        "units": &planned_units,
        "shared_gates": &shared_gates,
        "blockers": &blockers,
    });
    let plan_digest = sha256_hex(&serde_json::to_vec(&digest_payload).expect("digest json"));

    Ok(Plan {
        schema: PLAN_SCHEMA.to_string(),
        batch_sha: snapshot.commit_sha.clone(),
        batch_tree: snapshot.tree_sha.clone(),
        map_version: registry.map_version,
        hash_algo: HASH_ALGO.to_string(),
        registry_sha256: options.registry_sha256.clone(),
        registry_source: options.registry_source.clone(),
        fleet_version: options.fleet_version.clone(),
        plan_digest,
        promote_allowed,
        nondeployable,
        blockers,
        summary,
        order: topo_order,
        units: planned_units,
        shared_gates,
        unmapped_paths,
        unmapped_total,
        unmapped_digest,
        ignored_paths: ignored_count,
        mirror_paths: mirror_count,
        bot_only,
        diagnostics,
    })
}

/// Classify every tracked snapshot path into exactly one [`PathClass`].
/// Precedence: Mirror > Ignored > Owned > Classified > Unmapped.
pub fn classify_snapshot_paths(
    registry: &Registry,
    snapshot: &Snapshot,
) -> (BTreeMap<String, PathClass>, usize, usize, Vec<String>) {
    let bot_globs = compile_all(&registry.defaults.bot_globs).expect("validated");
    let mirror_globs = compile_all(&registry.defaults.mirror_files).expect("validated");
    let ignored_globs = compile_all(&registry.defaults.ignored_globs).expect("validated");

    let mut owned_globs = Vec::new();
    for sset in registry.shared.values() {
        owned_globs.extend(compile_all(&sset.globs).expect("validated"));
    }
    for u in &registry.units {
        owned_globs.extend(compile_all(&u.paths).expect("validated"));
        owned_globs.extend(compile_all(&u.lockfiles).expect("validated"));
        owned_globs.extend(compile_all(&u.tooling).expect("validated"));
        owned_globs.extend(compile_all(&u.iac_inputs).expect("validated"));
    }
    let mut unit_mirror_globs = Vec::new();
    let mut keep_ignored_globs = Vec::new();
    for u in &registry.units {
        unit_mirror_globs.extend(compile_all(&u.mirror_files).expect("validated"));
        keep_ignored_globs.extend(compile_all(&u.keep_ignored).expect("validated"));
    }

    let mut classified_globs = Vec::new();
    for e in &registry.exclusions {
        classified_globs.extend(compile_all(&e.paths).expect("validated"));
    }
    for cp in &registry.classified_paths {
        classified_globs.extend(compile_all(&cp.globs).expect("validated"));
    }

    let mut map = BTreeMap::new();
    let mut mirror_count = 0usize;
    let mut ignored_count = 0usize;
    let mut unmapped = Vec::new();

    for path in snapshot.entries.keys() {
        let cls = if any_match(&bot_globs, path)
            || any_match(&mirror_globs, path)
            || any_match(&unit_mirror_globs, path)
        {
            mirror_count += 1;
            PathClass::Mirror
        } else if any_match(&ignored_globs, path) && !any_match(&keep_ignored_globs, path) {
            ignored_count += 1;
            PathClass::Ignored
        } else if any_match(&owned_globs, path) {
            PathClass::Owned
        } else if any_match(&classified_globs, path) {
            PathClass::Classified
        } else {
            unmapped.push(path.clone());
            PathClass::Unmapped
        };
        map.insert(path.clone(), cls);
    }

    (map, mirror_count, ignored_count, unmapped)
}

fn add_dep_reasons(
    unit: &Unit,
    statuses: &BTreeMap<String, UnitStatus>,
    reasons: &mut Vec<Reason>,
) {
    let mut deps: Vec<&str> = unit.depends_on.iter().map(String::as_str).collect();
    deps.sort();
    deps.dedup();
    for dep in deps {
        let ds = statuses.get(dep).copied().unwrap_or(UnitStatus::Unchanged);
        if matches!(
            ds,
            UnitStatus::Select | UnitStatus::CarryForward | UnitStatus::UnmappedConservative
        ) {
            reasons.push(Reason::new(
                ReasonKind::Dependency,
                format!("depends on {dep} which is selected"),
                vec![],
                Some(dep.to_string()),
                None,
            ));
        }
    }
}

fn map_diff_paths(
    cur: &BTreeMap<String, (u32, String)>,
    base: &BTreeMap<String, (u32, String)>,
) -> Vec<String> {
    let mut changed = Vec::new();
    let keys: BTreeSet<&str> = cur.keys().chain(base.keys()).map(String::as_str).collect();
    for k in keys {
        if cur.get(k) != base.get(k) {
            changed.push(k.to_string());
        }
    }
    changed
}

fn collect_diff_reasons(
    unit: &Unit,
    registry: &Registry,
    cur: &UnitHashes,
    base: &UnitHashes,
    reasons: &mut Vec<Reason>,
    shared_gate_changes: &mut BTreeMap<String, BTreeSet<String>>,
    shared_gate_affects: &mut BTreeMap<String, BTreeSet<String>>,
) {
    let own_diff = map_diff_paths(&cur.own_entries, &base.own_entries);
    if !own_diff.is_empty() {
        let sym_diff = map_diff_paths(&cur.symlink_entries, &base.symlink_entries);
        if !sym_diff.is_empty() {
            reasons.push(Reason::new(
                ReasonKind::Symlink,
                format!("symlink target changed for {}", unit.id),
                sym_diff,
                None,
                None,
            ));
        }
        reasons.push(Reason::new(
            ReasonKind::Direct,
            format!("direct inputs changed for {}", unit.id),
            own_diff,
            None,
            None,
        ));
    }
    let lock_diff = map_diff_paths(&cur.lock_entries, &base.lock_entries);
    if !lock_diff.is_empty() {
        reasons.push(Reason::new(
            ReasonKind::Lockfile,
            format!("lockfile changed for {}", unit.id),
            lock_diff,
            None,
            None,
        ));
    }
    let tool_diff = map_diff_paths(&cur.tool_entries, &base.tool_entries);
    if !tool_diff.is_empty() {
        reasons.push(Reason::new(
            ReasonKind::Tooling,
            format!("tooling inputs changed for {}", unit.id),
            tool_diff,
            None,
            None,
        ));
    }
    let iac_diff = map_diff_paths(&cur.iac_entries, &base.iac_entries);
    if !iac_diff.is_empty() {
        reasons.push(Reason::new(
            ReasonKind::Iac,
            format!("iac inputs changed for {}", unit.id),
            iac_diff,
            None,
            None,
        ));
    }
    for (sname, cur_comp) in &cur.shared_comps {
        let base_comp = base.shared_comps.get(sname);
        if base_comp != Some(cur_comp) {
            let empty_map = BTreeMap::new();
            let cur_e = cur.shared_entries.get(sname).unwrap_or(&empty_map);
            let base_e = base.shared_entries.get(sname).unwrap_or(&empty_map);
            let sdiff = map_diff_paths(cur_e, base_e);
            let kind = if sname.contains("tool")
                || matches!(registry.shared[sname].affects, SharedAffects::All)
            {
                ReasonKind::Tooling
            } else {
                ReasonKind::Shared
            };
            reasons.push(Reason::new(
                kind,
                format!("shared set {sname} changed"),
                sdiff.clone(),
                None,
                Some(sname.clone()),
            ));
            let gate_paths = shared_gate_changes.entry(sname.clone()).or_default();
            for p in sdiff {
                gate_paths.insert(p);
            }
            shared_gate_affects
                .entry(sname.clone())
                .or_default()
                .insert(unit.id.clone());
        }
    }
    if reasons.is_empty() && cur.own_hash != base.own_hash {
        reasons.push(Reason::new(
            ReasonKind::Direct,
            format!("unit recipe or metadata changed for {}", unit.id),
            vec![],
            None,
            None,
        ));
    }
}

fn active_non_excluded_ids(registry: &Registry) -> Vec<String> {
    registry
        .units
        .iter()
        .filter(|u| u.migration.status != "excluded")
        .map(|u| u.id.clone())
        .collect()
}

fn nearest_owners(registry: &Registry, path: &str) -> Vec<String> {
    let mut best_len = 0usize;
    let mut owners = BTreeSet::new();
    for u in &registry.units {
        if u.migration.status == "excluded" {
            continue;
        }
        for p in &u.paths {
            if let Ok(g) = crate::glob::Glob::compile(p) {
                let pref = g.literal_dir_prefix();
                if !pref.is_empty() && path.starts_with(pref) {
                    if pref.len() > best_len {
                        best_len = pref.len();
                        owners.clear();
                        owners.insert(u.id.clone());
                    } else if pref.len() == best_len {
                        owners.insert(u.id.clone());
                    }
                }
            }
        }
    }
    owners.into_iter().collect()
}

fn expand_dependents(registry: &Registry, seed: &BTreeSet<String>) -> BTreeSet<String> {
    let mut rev: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for u in &registry.units {
        for d in &u.depends_on {
            rev.entry(d.as_str()).or_default().push(u.id.as_str());
        }
    }
    let mut out = seed.clone();
    let mut stack: Vec<String> = seed.iter().cloned().collect();
    while let Some(cur) = stack.pop() {
        if let Some(children) = rev.get(cur.as_str()) {
            for &ch in children {
                if out.insert(ch.to_string()) {
                    stack.push(ch.to_string());
                }
            }
        }
    }
    out
}

/// Render a human-readable summary of a [`Plan`].
pub fn format_plan_text(plan: &Plan, explain: bool) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "deploy-plan/v1 batch={} map_version={} promote_allowed={} nondeployable={} bot_only={}\n",
        plan.batch_sha, plan.map_version, plan.promote_allowed, plan.nondeployable, plan.bot_only
    ));
    out.push_str(&format!(
        "summary: selected={} carry_forward={} unchanged={} blocked={} unmapped={} excluded={} no_baseline={} requested={}\n",
        plan.summary.selected,
        plan.summary.carry_forward,
        plan.summary.unchanged,
        plan.summary.blocked,
        plan.summary.unmapped,
        plan.summary.excluded,
        plan.summary.no_baseline,
        plan.summary.requested
    ));
    for b in &plan.blockers {
        out.push_str(&format!(
            "BLOCKER [{}]: {} (total={})\n",
            b.kind, b.detail, b.total
        ));
    }
    for u in &plan.units {
        let status = match u.status {
            UnitStatus::Select => "select",
            UnitStatus::CarryForward => "carry-forward",
            UnitStatus::Unchanged => "unchanged",
            UnitStatus::UnmappedConservative => "unmapped-conservative",
            UnitStatus::Blocked => "blocked",
            UnitStatus::Excluded => "excluded",
        };
        if explain || u.status != UnitStatus::Unchanged {
            out.push_str(&format!(
                "  {} [{}] requested={}\n",
                u.id, status, u.requested
            ));
            if explain {
                for r in &u.reasons {
                    out.push_str(&format!("    - {:?}: {}\n", r.kind, r.detail));
                }
            }
        }
    }
    out
}
