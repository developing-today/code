//! `fleet-release` — pure-Rust version algebra, tag grammar, release
//! attestation, ledger, concurrency model, and atomic release engine.
//!
//! Normative specification:
//! `doc/2026-12-15T12-07-22Z_design_version-algebra/spec.md` (30 oracles in §14).
//!
//! Only [`store`] performs external I/O (`GitCli`, `GhCli`, `SystemClock`); all
//! other modules are pure.

pub mod attest;
pub mod bump;
pub mod cf_versions;
pub mod grammar;
pub mod grandfather;
pub mod ledger;
pub mod model;
pub mod plan;
pub mod prerelease;
pub mod record_commit;
pub mod store;
pub mod version;

/// Exact 30 oracle names from spec §14.
pub const SPEC_ORACLES: &[&str] = &[
    "major-pinned-zero",
    "version-file-bare",
    "single-tag-form",
    "clean-tag-shape",
    "attestation-required",
    "tag-immutability",
    "same-commit-tag-set",
    "repo-bump-by-kind",
    "feature-deploy-no-clean-tags",
    "class-precedence",
    "changed-units-only",
    "exactly-next",
    "version-file-mirrors-tag",
    "kind-is-derived",
    "prerelease-core-is-next",
    "promotion-mints-cores",
    "counter-rules",
    "prerelease-string-unique",
    "metadata-field-order",
    "derivation-shape",
    "dirty-never-deploys",
    "counter-from-record",
    "clean-order-is-lexicographic",
    "prerelease-sandwich",
    "latest-is-a-pointer",
    "attestation-complete",
    "ledger-mirrors-tags",
    "concurrent-deploys-serialize",
    "deploy-tag-set-atomic",
    "redeploy-idempotent",
];

// Re-exports of primary API types.
pub use attest::{
    ATTESTATION_HEADER, AttestStage, Attestation, DEFAULT_GATE_ID, EVIDENCE_SCHEMA,
    EVIDENCE_SET_SCHEMA, Evidence, EvidenceCheck, EvidenceDestination, EvidenceSet, GateRun,
    LiveVerify, ReleaseTimings, RunMetadata, canonical_json_value, compute_deploy_id, sha256_bytes,
    sha256_hex,
};
pub use bump::{
    ChangeClass, ClassEvidence, DeployKind, Enrollment, RefKind, VersionFileUpdate,
    check_exactly_next, derive_kind, next_version, parse_class_trailers, plan_version_file_updates,
    repo_bump, resolve_class,
};
pub use grammar::{
    Digest, SLUG_MAX_LEN, Sha, Slug, TagParseError, UnitName, UtcStamp, format_build_meta,
    format_tag, format_version, is_bare_clean_version, is_clean_tag, parse_build_meta, parse_core,
    parse_nat, parse_tag, parse_version, slugify,
};
pub use grandfather::{
    GrandfatherEntry, LegacyTagClass, classify_tag_name, default_grandfathered, is_grandfathered,
    parse_ls_remote_lines,
};
pub use ledger::{
    AuditReport, DEFAULT_LEDGER_REF, DEPLOY_RECORDS_SCHEMA, DeployRecordLastAttempt,
    DeployRecordLastReleased, DeployRecordUnit, DeployRecords, LEDGER_META_SCHEMA, LEDGER_SCHEMA,
    LEDGER_STATE_SCHEMA, LastAttemptRecord, LastReleasedRecord, LedgerDelta, LedgerDiagnostic,
    LedgerLogEntry, LedgerMeta, LedgerState, UnitLedgerState, audit_ledger, build_deploy_records,
};
pub use plan::{
    Ancestry, AttestedTag, Facts, GhReleaseSpec, MintPlan, PlannedTag, Refusal, ReleaseRequest,
    Stage, TagAttestation, TagDiagnostic, TagState, TxPlan, UnitRequest, plan, plan_release,
};
pub use prerelease::{
    DeriveBranch, PreLineKey, derive_version, is_dirty_version_string, make_minted_prerelease,
    next_counter, prerelease_core_repo, prerelease_core_unit, reject_dirty_artifact,
};
pub use record_commit::{
    DEFAULT_JITTER_MAX_SECONDS, DEFAULT_MAX_ATTEMPTS, DEFAULT_RETRY_BASE_SECONDS, MainFileSnapshot,
    MainRecorder, RecordOutcome, RecordRetryPolicy, plan_record_commit, record_with_retry,
};
pub use store::{
    AttemptRequest, BackendError, Clock, Engine, EngineConfig, EngineError, Forge, GhAsset, GhCli,
    GhRelease, GhReleasePatch, GitCli, Identity, LedgerCommit, NewTag, PushResult, PushSet, RawTag,
    RejectInfo, ReleaseResult, RepoSnapshot, SystemClock, TagStore,
};
pub use version::{BuildMeta, Core, Counter, Line, PreRelease, Tag, Version, VersionKey};
