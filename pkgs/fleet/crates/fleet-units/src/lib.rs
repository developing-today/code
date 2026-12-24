//! `fleet-units` — versioned deployable-unit ownership/dependency registry
//! (`deploy-units/v1`), canonical `fu-hash/1` Merkle input hashing, pure
//! affected-unit planner (`deploy-plan/v1`), immutable `git ls-tree -r -z`
//! snapshot adapter, and registry completeness checker
//! (`deploy-registry-check/v1`).
//!
//! Named property/model-based test oracles live in
//! `tests/planner_properties.rs` and `tests/registry_validation.rs`:
//! - `plan-deterministic-pure`
//! - `selection-monotone`
//! - `shared-change-selects-users-only`
//! - `lockfile-selects-owner-and-dependents`
//! - `tooling-affects-all-or-users`
//! - `iac-input-selects-iac-unit`
//! - `unmapped-never-silent`
//! - `carry-forward-until-released`
//! - `plan-idempotent-fixpoint`
//! - `no-silent-skip`
//! - `summary-partitions-units`
//! - `path-classification-total`
//! - `hash-iff-content`
//! - `record-commit-noop`
//! - `rebase-hash-agrees-with-stored`
//! - `glob-differential`
//! - `prefix-index-sound`
//! - `validator-rejects`
//! - `topological-order`
//! - `symlink-resolution`

pub mod coverage;
pub mod git;
pub mod glob;
pub mod hash;
pub mod model;
pub mod planner;
pub mod snapshot;
pub mod validate;

pub use coverage::{RegistryCheckReport, check_registry, format_check_text};
pub use glob::{Glob, GlobError};
pub use hash::{MatchStats, UnitHashes, compute_all_hashes, sha256_hex};
pub use model::{
    AttemptOutcome, AttemptRecord, HASH_ALGO, PLAN_SCHEMA, ParseError, RECORDS_SCHEMA,
    REGISTRY_CHECK_SCHEMA, REGISTRY_SCHEMA, Records, Registry, ReleasedRecord, SharedAffects, Unit,
    UnitKind, UnitRecord, UnmappedPolicy, UnmappedScope,
};
pub use planner::{
    AncestryState, Blocker, Diagnostic, PathClass, Plan, PlanOptions, PlanSummary, PlannedUnit,
    Reason, ReasonKind, SharedGate, UnitStatus, classify_snapshot_paths, format_plan_text, plan,
};
pub use snapshot::{
    ObjectFormat, ShaError, Snapshot, SymlinkOutcome, TreeEntry, validate_immutable_sha,
};
pub use validate::{ValidatedRegistry, ValidationError, is_valid_unit_id, validate_registry};
