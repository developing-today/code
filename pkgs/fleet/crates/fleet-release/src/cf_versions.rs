//! Pure Cloudflare Workers Versions deployment state machine and OpenTofu
//! target selector (`#25903` slice 1).
//!
//! Normative design references:
//! - `doc/2026-12-15T08-58-05Z_design_unified-deploy-pmid/design.md`
//!   (§4 items 21–23, 28 and §7.4).
//! - `doc/2026-10-31T23-00-00Z_design_cloudflare_worker_deployment_standard.md`.
//!
//! Pure module: zero filesystem, process, network, or wall-clock I/O. All
//! transitions are fail-closed and atomic (a rejected event leaves state and
//! audit history completely unchanged).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::grammar::{Sha, UnitName};

/// Maximum accepted length for a Cloudflare Worker version ID.
pub const MAX_VERSION_ID_LEN: usize = 128;

/// Maximum accepted length for an OpenTofu resource or module identifier.
pub const MAX_TOFU_IDENT_LEN: usize = 64;

/// Maximum accepted segment count in an OpenTofu module path.
pub const MAX_MODULE_PATH_SEGMENTS: usize = 16;

/// Maximum accepted total byte length of an OpenTofu module path.
pub const MAX_MODULE_PATH_LEN: usize = 256;

/// Maximum accepted length for a binding name.
pub const MAX_BINDING_NAME_LEN: usize = 128;

/// Errors returned by the Cloudflare versions state machine and OpenTofu target
/// selector. Every variant represents a fail-closed refusal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CfVersionError {
    InvalidVersionId(String),
    InvalidSha(String),
    InvalidBindingName(String),
    InvalidUnitName(String),
    InvalidResourceKind(String),
    InvalidResourceName(String),
    InvalidModulePath(String),
    EmptyReason,
    ControlCharacter {
        field: &'static str,
    },
    EmptyTargetSet,
    NonZeroInitialTraffic {
        got: u8,
    },
    InvalidPromotionTraffic {
        got: u8,
    },
    ActiveTrafficMismatch {
        expected_version: String,
        active_version: String,
        active_traffic_pct: u8,
    },
    NotDeployable {
        version_id: String,
    },
    MissingBindings {
        version_id: String,
        missing: Vec<String>,
    },
    VersionMismatch {
        expected: String,
        got: String,
    },
    ShaMismatch {
        expected: String,
        reported: String,
    },
    HealthCheckFailed {
        version_id: String,
    },
    InvalidTransition {
        from: &'static str,
        event: &'static str,
    },
    BootstrapNotAllowedWithExistingVersion {
        existing_version: String,
    },
    BootstrapModeRequired,
    NoRollbackTarget,
    UnsupportedUnitClass {
        class: String,
    },
    TeardownDisallowed,
    DuplicateTarget(String),
}

impl fmt::Display for CfVersionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidVersionId(s) => write!(f, "invalid Cloudflare version id '{s}'"),
            Self::InvalidSha(s) => {
                write!(f, "invalid commit sha '{s}' (expected 40 lowercase hex)")
            }
            Self::InvalidBindingName(s) => write!(f, "invalid binding name '{s}'"),
            Self::InvalidUnitName(s) => write!(f, "invalid unit name '{s}'"),
            Self::InvalidResourceKind(s) => write!(f, "invalid OpenTofu resource kind '{s}'"),
            Self::InvalidResourceName(s) => write!(f, "invalid OpenTofu resource name '{s}'"),
            Self::InvalidModulePath(s) => write!(f, "invalid OpenTofu module path '{s}'"),
            Self::EmptyReason => write!(f, "reason must be non-empty"),
            Self::ControlCharacter { field } => {
                write!(f, "{field} must not contain control characters")
            }
            Self::EmptyTargetSet => write!(f, "OpenTofu target set must be non-empty"),
            Self::NonZeroInitialTraffic { got } => {
                write!(f, "staged candidate traffic must be 0%, got {got}%")
            }
            Self::InvalidPromotionTraffic { got } => {
                write!(f, "promotion traffic must be 100%, got {got}%")
            }
            Self::ActiveTrafficMismatch {
                expected_version,
                active_version,
                active_traffic_pct,
            } => write!(
                f,
                "post-promotion read-back mismatch: expected {expected_version} at 100%, got {active_version} at {active_traffic_pct}%"
            ),
            Self::NotDeployable { version_id } => {
                write!(
                    f,
                    "version '{version_id}' failed ?deployable=true pre-check"
                )
            }
            Self::MissingBindings {
                version_id,
                missing,
            } => write!(
                f,
                "version '{version_id}' lacks required bindings: {}",
                missing.join(", ")
            ),
            Self::VersionMismatch { expected, got } => {
                write!(f, "version id mismatch: expected '{expected}', got '{got}'")
            }
            Self::ShaMismatch { expected, reported } => {
                write!(
                    f,
                    "/version SHA gate mismatch: expected '{expected}', reported '{reported}'"
                )
            }
            Self::HealthCheckFailed { version_id } => {
                write!(
                    f,
                    "post-promotion /healthz failed for version '{version_id}'"
                )
            }
            Self::InvalidTransition { from, event } => {
                write!(
                    f,
                    "invalid transition: cannot apply '{event}' from state '{from}'"
                )
            }
            Self::BootstrapNotAllowedWithExistingVersion { existing_version } => write!(
                f,
                "bootstrap exception forbidden: existing version '{existing_version}' already exists"
            ),
            Self::BootstrapModeRequired => {
                write!(
                    f,
                    "bootstrap deploy requires DeployMode::BootstrapFirstDeploy"
                )
            }
            Self::NoRollbackTarget => {
                write!(f, "no eligible rollback target available")
            }
            Self::UnsupportedUnitClass { class } => {
                write!(
                    f,
                    "OpenTofu target selection requires unit class 'cloudflare', got '{class}'"
                )
            }
            Self::TeardownDisallowed => {
                write!(
                    f,
                    "automated teardown/destroy is disallowed; teardown requires a separate manual operation"
                )
            }
            Self::DuplicateTarget(addr) => write!(f, "duplicate OpenTofu target '{addr}'"),
        }
    }
}

impl std::error::Error for CfVersionError {}

/// Validated Cloudflare Worker version identifier.
///
/// Accepts non-empty ASCII `[A-Za-z0-9_-]` up to [`MAX_VERSION_ID_LEN`] bytes
/// that does not start with `'-'` (preventing CLI flag confusion). Rejects
/// whitespace, control characters, path separators, and shell metacharacters.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct VersionId(String);

impl<'de> Deserialize<'de> for VersionId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw).map_err(serde::de::Error::custom)
    }
}

impl VersionId {
    pub fn parse(raw: &str) -> Result<Self, CfVersionError> {
        if raw.is_empty()
            || raw.len() > MAX_VERSION_ID_LEN
            || raw.starts_with('-')
            || !raw
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(CfVersionError::InvalidVersionId(raw.to_string()));
        }
        Ok(Self(raw.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for VersionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Strictly parse a full 40-character lowercase hex commit SHA.
pub fn parse_commit_sha(raw: &str) -> Result<Sha, CfVersionError> {
    Sha::full(raw).map_err(|_| CfVersionError::InvalidSha(raw.to_string()))
}

fn validate_binding_name(raw: &str) -> Result<(), CfVersionError> {
    if raw.is_empty()
        || raw.len() > MAX_BINDING_NAME_LEN
        || !raw.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(CfVersionError::InvalidBindingName(raw.to_string()));
    }
    Ok(())
}

fn validate_reason(raw: &str) -> Result<String, CfVersionError> {
    if raw.chars().any(char::is_control) {
        return Err(CfVersionError::ControlCharacter { field: "reason" });
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CfVersionError::EmptyReason);
    }
    Ok(trimmed.to_string())
}

fn check_required_bindings(
    version_id: &VersionId,
    required: &BTreeSet<String>,
    observed: &BTreeSet<String>,
) -> Result<(), CfVersionError> {
    let missing: Vec<String> = required
        .iter()
        .filter(|name| !observed.contains(*name))
        .cloned()
        .collect();
    if !missing.is_empty() {
        return Err(CfVersionError::MissingBindings {
            version_id: version_id.as_str().to_string(),
            missing,
        });
    }
    Ok(())
}

/// Source prefix for Cloudflare version tags (design §4 item 21).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TagSource {
    Git,
    Gha,
}

impl TagSource {
    pub fn prefix(self) -> &'static str {
        match self {
            Self::Git => "git",
            Self::Gha => "gha",
        }
    }
}

/// Format the canonical Cloudflare version tag (`git-<sha12>` / `gha-<sha12>`).
pub fn format_version_tag(source: TagSource, sha: &Sha) -> Result<String, CfVersionError> {
    if !sha.is_full() {
        return Err(CfVersionError::InvalidSha(sha.as_str().to_string()));
    }
    Ok(format!("{}-{}", source.prefix(), sha.short(12)))
}

/// Format the canonical Cloudflare version message carrying the full 40-hex SHA.
pub fn format_version_message(sha: &Sha, note: Option<&str>) -> Result<String, CfVersionError> {
    if !sha.is_full() {
        return Err(CfVersionError::InvalidSha(sha.as_str().to_string()));
    }
    let extra = match note {
        None => None,
        Some(raw) => {
            if raw.chars().any(char::is_control) {
                return Err(CfVersionError::ControlCharacter { field: "note" });
            }
            let trimmed = raw.trim();
            (!trimmed.is_empty()).then_some(trimmed)
        }
    };
    match extra {
        Some(extra) => Ok(format!("deploy {} {extra}", sha.as_str())),
        None => Ok(format!("deploy {}", sha.as_str())),
    }
}

/// Deployment mode for a Cloudflare Worker unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeployMode {
    /// Standard versions flow: upload ≠ deploy, 0% staging, `/version` gate, promote.
    VersionsFlow,
    /// Named bootstrap exception (design §4 item 23, #1829/#18233): only valid
    /// when no prior Worker version exists.
    BootstrapFirstDeploy,
}

/// Metadata for a retained Worker version considered during rollback selection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetainedVersion {
    pub version_id: VersionId,
    pub sha: Sha,
    /// Monotonic deployment generation counter (higher = newer).
    pub generation: u64,
    /// Result of Cloudflare `?deployable=true` pre-check.
    pub deployable: bool,
    /// Observed binding names carried by this retained version.
    pub bindings: BTreeSet<String>,
}

/// Immutable deployment plan governing a single [`CfDeployMachine`] run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CfDeployPlan {
    pub unit: UnitName,
    pub expected_sha: Sha,
    pub mode: DeployMode,
    pub tag_source: TagSource,
    pub required_bindings: BTreeSet<String>,
    pub previous_version: Option<VersionId>,
}

impl CfDeployPlan {
    /// Validate plan invariants before constructing a state machine.
    pub fn validate(&self) -> Result<(), CfVersionError> {
        if !self.expected_sha.is_full() {
            return Err(CfVersionError::InvalidSha(
                self.expected_sha.as_str().to_string(),
            ));
        }
        for binding in &self.required_bindings {
            validate_binding_name(binding)?;
        }
        if self.mode == DeployMode::BootstrapFirstDeploy
            && let Some(prev) = &self.previous_version
        {
            return Err(CfVersionError::BootstrapNotAllowedWithExistingVersion {
                existing_version: prev.as_str().to_string(),
            });
        }
        Ok(())
    }

    /// Canonical version tag (`git-<sha12>` or `gha-<sha12>`).
    pub fn version_tag(&self) -> Result<String, CfVersionError> {
        format_version_tag(self.tag_source, &self.expected_sha)
    }

    /// Canonical version message (`deploy <full-sha>`).
    pub fn version_message(&self, note: Option<&str>) -> Result<String, CfVersionError> {
        format_version_message(&self.expected_sha, note)
    }
}

/// Deterministically select a safe rollback target from `candidates`.
///
/// Eligibility rules (fail-closed):
/// - Must not equal `failed_version` (never roll back onto the failing candidate).
/// - Must have `deployable == true`.
/// - Must carry every binding in `required_bindings`.
/// - Must have a full 40-hex `sha`.
/// - If duplicate entries exist for the same `version_id`, ALL entries must be
///   eligible AND agree on `generation` and `sha` (any ineligible or conflicting
///   record disqualifies that `version_id` fail-closed).
///
/// Deterministic precedence (100% permutation-invariant):
/// 1. If `preferred_previous` is `Some(id)` and appears as an eligible candidate,
///    select it.
/// 2. Otherwise select the eligible candidate with the highest `generation`,
///    breaking ties by lexicographically smallest `version_id`.
pub fn select_rollback_target(
    candidates: &[RetainedVersion],
    failed_version: Option<&VersionId>,
    preferred_previous: Option<&VersionId>,
    required_bindings: &BTreeSet<String>,
) -> Result<VersionId, CfVersionError> {
    for binding in required_bindings {
        validate_binding_name(binding)?;
    }
    let is_entry_eligible = |c: &RetainedVersion| {
        failed_version != Some(&c.version_id)
            && c.deployable
            && c.sha.is_full()
            && c.bindings.iter().all(|b| validate_binding_name(b).is_ok())
            && required_bindings.iter().all(|b| c.bindings.contains(b))
    };

    let mut disqualified: BTreeSet<&VersionId> = BTreeSet::new();
    let mut seen: BTreeMap<&VersionId, (u64, &Sha, &BTreeSet<String>)> = BTreeMap::new();
    for c in candidates {
        if !is_entry_eligible(c) {
            disqualified.insert(&c.version_id);
            continue;
        }
        match seen.get(&c.version_id) {
            None => {
                seen.insert(&c.version_id, (c.generation, &c.sha, &c.bindings));
            }
            Some(&(prev_gen, prev_sha, prev_bindings)) => {
                if prev_gen != c.generation
                    || prev_sha != &c.sha
                    || prev_bindings != &c.bindings
                {
                    disqualified.insert(&c.version_id);
                }
            }
        }
    }

    let eligible: Vec<&RetainedVersion> = candidates
        .iter()
        .filter(|c| !disqualified.contains(&c.version_id))
        .collect();

    if let Some(prev) = preferred_previous
        && eligible.iter().any(|c| &c.version_id == prev)
    {
        return Ok(prev.clone());
    }

    eligible
        .into_iter()
        .min_by(|a, b| {
            b.generation
                .cmp(&a.generation)
                .then_with(|| a.version_id.cmp(&b.version_id))
        })
        .map(|c| c.version_id.clone())
        .ok_or(CfVersionError::NoRollbackTarget)
}

/// Explicit state of a Cloudflare Workers Versions deployment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum CfDeployState {
    Planned,
    Uploaded {
        version_id: VersionId,
    },
    Verified {
        version_id: VersionId,
        reported_sha: Sha,
    },
    Promoted {
        version_id: VersionId,
    },
    Restored {
        to_version_id: VersionId,
        reason: String,
    },
    Aborted {
        reason: String,
    },
}

impl CfDeployState {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Planned => "planned",
            Self::Uploaded { .. } => "uploaded",
            Self::Verified { .. } => "verified",
            Self::Promoted { .. } => "promoted",
            Self::Restored { .. } => "restored",
            Self::Aborted { .. } => "aborted",
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Restored { .. } | Self::Aborted { .. })
    }

    pub fn active_candidate(&self) -> Option<&VersionId> {
        match self {
            Self::Uploaded { version_id }
            | Self::Verified { version_id, .. }
            | Self::Promoted { version_id } => Some(version_id),
            Self::Planned | Self::Restored { .. } | Self::Aborted { .. } => None,
        }
    }
}

/// Pure audit record appended on every accepted transition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CfTransitionRecord {
    pub from: String,
    pub to: String,
    pub event: String,
    pub bootstrap_exception: bool,
    pub version_id: Option<VersionId>,
    pub reported_sha: Option<Sha>,
    pub detail: Option<String>,
}

/// Typed transition input for [`CfDeployMachine::step`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CfDeployEvent {
    Upload {
        version_id: String,
        staged_traffic_pct: u8,
        deployable: bool,
        bindings: BTreeSet<String>,
    },
    VerifyVersionGate {
        version_id: String,
        reported_sha: String,
        observed_traffic_pct: u8,
    },
    Promote {
        version_id: String,
        target_traffic_pct: u8,
        active_version_after: String,
        active_traffic_pct_after: u8,
        healthz_ok: bool,
    },
    BootstrapFirstDeploy {
        version_id: String,
        reported_sha: String,
        healthz_ok: bool,
        bindings: BTreeSet<String>,
    },
    Restore {
        candidates: Vec<RetainedVersion>,
        reason: String,
    },
    Abort {
        reason: String,
    },
}

/// Pure, fail-closed Cloudflare Workers Versions deployment state machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CfDeployMachine {
    plan: CfDeployPlan,
    state: CfDeployState,
    history: Vec<CfTransitionRecord>,
}

impl CfDeployMachine {
    pub fn new(plan: CfDeployPlan) -> Result<Self, CfVersionError> {
        plan.validate()?;
        Ok(Self {
            plan,
            state: CfDeployState::Planned,
            history: Vec::new(),
        })
    }

    pub fn plan(&self) -> &CfDeployPlan {
        &self.plan
    }

    pub fn state(&self) -> &CfDeployState {
        &self.state
    }

    pub fn history(&self) -> &[CfTransitionRecord] {
        &self.history
    }

    /// Transition `Planned` -> `Uploaded { version_id }` with strict 0% staging,
    /// `?deployable=true` pre-check, and required-bindings enforcement.
    pub fn upload(
        &mut self,
        version_id_raw: &str,
        staged_traffic_pct: u8,
        deployable: bool,
        observed_bindings: &BTreeSet<String>,
    ) -> Result<&CfDeployState, CfVersionError> {
        if !matches!(self.state, CfDeployState::Planned) {
            return Err(CfVersionError::InvalidTransition {
                from: self.state.name(),
                event: "upload",
            });
        }
        let version_id = VersionId::parse(version_id_raw)?;
        if staged_traffic_pct != 0 {
            return Err(CfVersionError::NonZeroInitialTraffic {
                got: staged_traffic_pct,
            });
        }
        if !deployable {
            return Err(CfVersionError::NotDeployable {
                version_id: version_id.as_str().to_string(),
            });
        }
        check_required_bindings(&version_id, &self.plan.required_bindings, observed_bindings)?;

        let next = CfDeployState::Uploaded {
            version_id: version_id.clone(),
        };
        self.history.push(CfTransitionRecord {
            from: self.state.name().to_string(),
            to: next.name().to_string(),
            event: "upload".to_string(),
            bootstrap_exception: false,
            version_id: Some(version_id),
            reported_sha: None,
            detail: Some("staged at 0% traffic".to_string()),
        });
        self.state = next;
        Ok(&self.state)
    }

    /// Transition `Uploaded` -> `Verified { version_id, reported_sha }` after
    /// verifying `/version` reports the exact expected 40-hex commit SHA while
    /// the candidate remains at 0% staged traffic.
    pub fn verify_version_gate(
        &mut self,
        version_id_raw: &str,
        reported_sha_raw: &str,
        observed_traffic_pct: u8,
    ) -> Result<&CfDeployState, CfVersionError> {
        let staged_id = match &self.state {
            CfDeployState::Uploaded { version_id } => version_id.clone(),
            other => {
                return Err(CfVersionError::InvalidTransition {
                    from: other.name(),
                    event: "verify_version_gate",
                });
            }
        };
        let version_id = VersionId::parse(version_id_raw)?;
        if version_id != staged_id {
            return Err(CfVersionError::VersionMismatch {
                expected: staged_id.as_str().to_string(),
                got: version_id.as_str().to_string(),
            });
        }
        if observed_traffic_pct != 0 {
            return Err(CfVersionError::NonZeroInitialTraffic {
                got: observed_traffic_pct,
            });
        }
        let reported_sha = parse_commit_sha(reported_sha_raw)?;
        if reported_sha != self.plan.expected_sha {
            return Err(CfVersionError::ShaMismatch {
                expected: self.plan.expected_sha.as_str().to_string(),
                reported: reported_sha.as_str().to_string(),
            });
        }

        let next = CfDeployState::Verified {
            version_id: version_id.clone(),
            reported_sha: reported_sha.clone(),
        };
        self.history.push(CfTransitionRecord {
            from: self.state.name().to_string(),
            to: next.name().to_string(),
            event: "verify_version_gate".to_string(),
            bootstrap_exception: false,
            version_id: Some(version_id),
            reported_sha: Some(reported_sha),
            detail: Some("/version exact-SHA gate passed".to_string()),
        });
        self.state = next;
        Ok(&self.state)
    }

    /// Transition `Verified` -> `Promoted { version_id }` at 100% traffic with
    /// post-promotion read-back verification and `/healthz` check.
    pub fn promote(
        &mut self,
        version_id_raw: &str,
        target_traffic_pct: u8,
        active_version_after_raw: &str,
        active_traffic_pct_after: u8,
        healthz_ok: bool,
    ) -> Result<&CfDeployState, CfVersionError> {
        let (verified_id, verified_sha) = match &self.state {
            CfDeployState::Verified {
                version_id,
                reported_sha,
            } => (version_id.clone(), reported_sha.clone()),
            other => {
                return Err(CfVersionError::InvalidTransition {
                    from: other.name(),
                    event: "promote",
                });
            }
        };
        if verified_sha != self.plan.expected_sha {
            return Err(CfVersionError::ShaMismatch {
                expected: self.plan.expected_sha.as_str().to_string(),
                reported: verified_sha.as_str().to_string(),
            });
        }
        let version_id = VersionId::parse(version_id_raw)?;
        if version_id != verified_id {
            return Err(CfVersionError::VersionMismatch {
                expected: verified_id.as_str().to_string(),
                got: version_id.as_str().to_string(),
            });
        }
        if target_traffic_pct != 100 {
            return Err(CfVersionError::InvalidPromotionTraffic {
                got: target_traffic_pct,
            });
        }
        let active_after = VersionId::parse(active_version_after_raw)?;
        if active_after != verified_id || active_traffic_pct_after != 100 {
            return Err(CfVersionError::ActiveTrafficMismatch {
                expected_version: verified_id.as_str().to_string(),
                active_version: active_after.as_str().to_string(),
                active_traffic_pct: active_traffic_pct_after,
            });
        }
        if !healthz_ok {
            return Err(CfVersionError::HealthCheckFailed {
                version_id: verified_id.as_str().to_string(),
            });
        }

        let next = CfDeployState::Promoted {
            version_id: version_id.clone(),
        };
        self.history.push(CfTransitionRecord {
            from: self.state.name().to_string(),
            to: next.name().to_string(),
            event: "promote".to_string(),
            bootstrap_exception: false,
            version_id: Some(version_id),
            reported_sha: Some(verified_sha),
            detail: Some("promoted to 100% traffic and /healthz ok".to_string()),
        });
        self.state = next;
        Ok(&self.state)
    }

    /// Execute the named bootstrap exception for a Worker's first-ever deploy
    /// (`DeployMode::BootstrapFirstDeploy` and `previous_version.is_none()`).
    ///
    /// Still enforces valid version id, required bindings, exact-SHA `/version`
    /// verification, and `/healthz` ok, recording both `verified` and
    /// `promoted` audit entries flagged `bootstrap_exception: true` so the
    /// invariant "no `Promoted` without exact-SHA verification" holds universally.
    pub fn bootstrap_first_deploy(
        &mut self,
        version_id_raw: &str,
        reported_sha_raw: &str,
        healthz_ok: bool,
        observed_bindings: &BTreeSet<String>,
    ) -> Result<&CfDeployState, CfVersionError> {
        if !matches!(self.state, CfDeployState::Planned) {
            return Err(CfVersionError::InvalidTransition {
                from: self.state.name(),
                event: "bootstrap_first_deploy",
            });
        }
        if self.plan.mode != DeployMode::BootstrapFirstDeploy {
            return Err(CfVersionError::BootstrapModeRequired);
        }
        if let Some(prev) = &self.plan.previous_version {
            return Err(CfVersionError::BootstrapNotAllowedWithExistingVersion {
                existing_version: prev.as_str().to_string(),
            });
        }
        let version_id = VersionId::parse(version_id_raw)?;
        check_required_bindings(&version_id, &self.plan.required_bindings, observed_bindings)?;
        let reported_sha = parse_commit_sha(reported_sha_raw)?;
        if reported_sha != self.plan.expected_sha {
            return Err(CfVersionError::ShaMismatch {
                expected: self.plan.expected_sha.as_str().to_string(),
                reported: reported_sha.as_str().to_string(),
            });
        }
        if !healthz_ok {
            return Err(CfVersionError::HealthCheckFailed {
                version_id: version_id.as_str().to_string(),
            });
        }

        self.history.push(CfTransitionRecord {
            from: CfDeployState::Planned.name().to_string(),
            to: "verified".to_string(),
            event: "bootstrap_first_deploy".to_string(),
            bootstrap_exception: true,
            version_id: Some(version_id.clone()),
            reported_sha: Some(reported_sha.clone()),
            detail: Some("bootstrap exception: exact-SHA /version verified".to_string()),
        });
        let next = CfDeployState::Promoted {
            version_id: version_id.clone(),
        };
        self.history.push(CfTransitionRecord {
            from: "verified".to_string(),
            to: next.name().to_string(),
            event: "bootstrap_first_deploy".to_string(),
            bootstrap_exception: true,
            version_id: Some(version_id),
            reported_sha: Some(reported_sha),
            detail: Some("bootstrap exception: initial version live at 100%".to_string()),
        });
        self.state = next;
        Ok(&self.state)
    }

    /// Deterministically restore an eligible previous version from `Uploaded`,
    /// `Verified`, or `Promoted`.
    pub fn restore(
        &mut self,
        candidates: &[RetainedVersion],
        reason_raw: &str,
    ) -> Result<VersionId, CfVersionError> {
        let failed_id = match &self.state {
            CfDeployState::Uploaded { version_id }
            | CfDeployState::Verified { version_id, .. }
            | CfDeployState::Promoted { version_id } => version_id.clone(),
            other => {
                return Err(CfVersionError::InvalidTransition {
                    from: other.name(),
                    event: "restore",
                });
            }
        };
        let reason = validate_reason(reason_raw)?;
        let target = select_rollback_target(
            candidates,
            Some(&failed_id),
            self.plan.previous_version.as_ref(),
            &self.plan.required_bindings,
        )?;
        let next = CfDeployState::Restored {
            to_version_id: target.clone(),
            reason: reason.clone(),
        };
        self.history.push(CfTransitionRecord {
            from: self.state.name().to_string(),
            to: next.name().to_string(),
            event: "restore".to_string(),
            bootstrap_exception: false,
            version_id: Some(target.clone()),
            reported_sha: None,
            detail: Some(reason),
        });
        self.state = next;
        Ok(target)
    }

    /// Abort a non-promoted deployment (`Planned`, `Uploaded`, or `Verified`).
    /// Promoted deployments must use [`Self::restore`].
    pub fn abort(&mut self, reason_raw: &str) -> Result<&CfDeployState, CfVersionError> {
        if !matches!(
            self.state,
            CfDeployState::Planned
                | CfDeployState::Uploaded { .. }
                | CfDeployState::Verified { .. }
        ) {
            return Err(CfVersionError::InvalidTransition {
                from: self.state.name(),
                event: "abort",
            });
        }
        let reason = validate_reason(reason_raw)?;
        let next = CfDeployState::Aborted {
            reason: reason.clone(),
        };
        self.history.push(CfTransitionRecord {
            from: self.state.name().to_string(),
            to: next.name().to_string(),
            event: "abort".to_string(),
            bootstrap_exception: false,
            version_id: self.state.active_candidate().cloned(),
            reported_sha: None,
            detail: Some(reason),
        });
        self.state = next;
        Ok(&self.state)
    }

    /// Dispatch a single [`CfDeployEvent`], preserving state and history on error.
    pub fn step(&mut self, event: CfDeployEvent) -> Result<&CfDeployState, CfVersionError> {
        match event {
            CfDeployEvent::Upload {
                version_id,
                staged_traffic_pct,
                deployable,
                bindings,
            } => self.upload(&version_id, staged_traffic_pct, deployable, &bindings),
            CfDeployEvent::VerifyVersionGate {
                version_id,
                reported_sha,
                observed_traffic_pct,
            } => self.verify_version_gate(&version_id, &reported_sha, observed_traffic_pct),
            CfDeployEvent::Promote {
                version_id,
                target_traffic_pct,
                active_version_after,
                active_traffic_pct_after,
                healthz_ok,
            } => self.promote(
                &version_id,
                target_traffic_pct,
                &active_version_after,
                active_traffic_pct_after,
                healthz_ok,
            ),
            CfDeployEvent::BootstrapFirstDeploy {
                version_id,
                reported_sha,
                healthz_ok,
                bindings,
            } => self.bootstrap_first_deploy(&version_id, &reported_sha, healthz_ok, &bindings),
            CfDeployEvent::Restore { candidates, reason } => {
                self.restore(&candidates, &reason)?;
                Ok(&self.state)
            }
            CfDeployEvent::Abort { reason } => self.abort(&reason),
        }
    }
}

// ---------------------------------------------------------------------------
// Pure OpenTofu target selector
// ---------------------------------------------------------------------------

/// Deployment unit classes matching `pkgs/deploy/deploy.py` `CLASSES`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnitClass {
    Cloudflare,
    Systemd,
    Launchd,
    Sandbox,
    Container,
}

impl UnitClass {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cloudflare => "cloudflare",
            Self::Systemd => "systemd",
            Self::Launchd => "launchd",
            Self::Sandbox => "sandbox",
            Self::Container => "container",
        }
    }
}

/// Supported standalone Cloudflare OpenTofu resource kinds (`cloudflare/cloudflare ~> 5.0`,
/// matching `infra/cloudflare/versions.tf` and
/// `doc/2026-11-24T02-42-57Z_research_cloudflare/docs/research-declarative-infra.md`).
///
/// Durable Object namespaces are intentionally excluded because
/// `cloudflare_workers_durable_object_namespace` is not a standalone resource
/// type in `cloudflare/cloudflare ~> 5.0`; `durable_object_namespace` is a
/// Workers API binding type managed via `cloudflare_workers_script` migrations
/// or Worker `exports` configuration rather than a standalone `-target`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TofuResourceKind {
    D1,
    R2,
    Kv,
    Worker,
}

impl TofuResourceKind {
    /// Strictly parse a resource kind token (case-sensitive lowercase).
    pub fn parse(raw: &str) -> Result<Self, CfVersionError> {
        match raw {
            "d1" | "cloudflare_d1_database" => Ok(Self::D1),
            "r2" | "cloudflare_r2_bucket" => Ok(Self::R2),
            "kv" | "cloudflare_workers_kv_namespace" => Ok(Self::Kv),
            "worker" | "cloudflare_workers_script" => Ok(Self::Worker),
            other => Err(CfVersionError::InvalidResourceKind(other.to_string())),
        }
    }

    /// Canonical OpenTofu resource type name.
    pub fn tofu_type(self) -> &'static str {
        match self {
            Self::D1 => "cloudflare_d1_database",
            Self::R2 => "cloudflare_r2_bucket",
            Self::Kv => "cloudflare_workers_kv_namespace",
            Self::Worker => "cloudflare_workers_script",
        }
    }

    /// Whether the resource holds persistent data (design §4 item 28).
    pub fn is_data_bearing(self) -> bool {
        !matches!(self, Self::Worker)
    }
}

/// Intent passed to the OpenTofu target selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TofuPlanIntent {
    /// Read-only dry-run plan (`tofu plan -input=false -lock=false`).
    DryRunPlan,
    /// Locking plan (`tofu plan -input=false`).
    Plan,
    /// Targeted apply (`tofu apply -input=false`).
    Apply,
    /// Automated destroy — always refused per design §4 item 28.
    Destroy,
}

/// Descriptor for a single OpenTofu resource target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TofuResourceDescriptor {
    pub kind: TofuResourceKind,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module_path: Option<String>,
}

impl TofuResourceDescriptor {
    /// Construct a descriptor from an untrusted resource kind string.
    pub fn from_raw(
        kind_raw: &str,
        name: impl Into<String>,
        module_path: Option<String>,
    ) -> Result<Self, CfVersionError> {
        let kind = TofuResourceKind::parse(kind_raw)?;
        let desc = Self {
            kind,
            name: name.into(),
            module_path,
        };
        desc.validate_address()?;
        Ok(desc)
    }

    /// Validate and return the canonical OpenTofu resource address.
    pub fn validate_address(&self) -> Result<String, CfVersionError> {
        validate_tofu_ident(&self.name)
            .map_err(|_| CfVersionError::InvalidResourceName(self.name.clone()))?;
        let resource_addr = format!("{}.{}", self.kind.tofu_type(), self.name);
        match &self.module_path {
            None => Ok(resource_addr),
            Some(path) => {
                let segments = validate_module_path(path)?;
                let mut full = String::new();
                for seg in segments {
                    full.push_str("module.");
                    full.push_str(seg);
                    full.push('.');
                }
                full.push_str(&resource_addr);
                Ok(full)
            }
        }
    }
}

/// Validate a single OpenTofu identifier: `[a-z][a-z0-9_-]*`, length `1..=64`.
///
/// Rejects empty strings, leading digits/hyphens (flag injection), uppercase,
/// dots, whitespace, control characters, path separators, and shell
/// metacharacters.
pub fn validate_tofu_ident(raw: &str) -> Result<(), CfVersionError> {
    let bytes = raw.as_bytes();
    if bytes.is_empty() || bytes.len() > MAX_TOFU_IDENT_LEN {
        return Err(CfVersionError::InvalidResourceName(raw.to_string()));
    }
    if !bytes[0].is_ascii_lowercase() {
        return Err(CfVersionError::InvalidResourceName(raw.to_string()));
    }
    if !bytes[1..]
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_' || *b == b'-')
    {
        return Err(CfVersionError::InvalidResourceName(raw.to_string()));
    }
    Ok(())
}

/// Validate a dot-separated OpenTofu module path (max
/// [`MAX_MODULE_PATH_SEGMENTS`] segments and [`MAX_MODULE_PATH_LEN`] bytes; each
/// segment must pass [`validate_tofu_ident`]).
pub fn validate_module_path(raw: &str) -> Result<Vec<&str>, CfVersionError> {
    if raw.is_empty() || raw.len() > MAX_MODULE_PATH_LEN {
        return Err(CfVersionError::InvalidModulePath(raw.to_string()));
    }
    let segments: Vec<&str> = raw.split('.').collect();
    if segments.len() > MAX_MODULE_PATH_SEGMENTS {
        return Err(CfVersionError::InvalidModulePath(raw.to_string()));
    }
    for seg in &segments {
        if validate_tofu_ident(seg).is_err() {
            return Err(CfVersionError::InvalidModulePath(raw.to_string()));
        }
    }
    Ok(segments)
}

/// Validated, deterministic OpenTofu invocation plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TofuTargetSelection {
    pub unit_class: UnitClass,
    pub intent: TofuPlanIntent,
    /// Sorted, deduplicated canonical OpenTofu resource addresses.
    pub targets: Vec<String>,
    /// Deterministic argv suitable for direct `Command::args` execution (no shell).
    pub args: Vec<String>,
}

/// Produce strictly validated, deterministic OpenTofu `-target=...` arguments.
///
/// Rejects:
/// - Non-`Cloudflare` unit classes.
/// - `TofuPlanIntent::Destroy` (teardown safety, design §4 item 28).
/// - Empty descriptor lists.
/// - Empty/malformed/shell-metacharacter resource names or module paths.
/// - Duplicate canonical target addresses.
pub fn select_tofu_targets(
    unit_class: UnitClass,
    intent: TofuPlanIntent,
    descriptors: &[TofuResourceDescriptor],
) -> Result<TofuTargetSelection, CfVersionError> {
    if unit_class != UnitClass::Cloudflare {
        return Err(CfVersionError::UnsupportedUnitClass {
            class: unit_class.as_str().to_string(),
        });
    }
    if intent == TofuPlanIntent::Destroy {
        return Err(CfVersionError::TeardownDisallowed);
    }
    if descriptors.is_empty() {
        return Err(CfVersionError::EmptyTargetSet);
    }

    let mut unique = BTreeSet::new();
    for desc in descriptors {
        let addr = desc.validate_address()?;
        if !unique.insert(addr.clone()) {
            return Err(CfVersionError::DuplicateTarget(addr));
        }
    }

    let targets: Vec<String> = unique.into_iter().collect();
    let mut args = match intent {
        TofuPlanIntent::DryRunPlan => {
            vec![
                "plan".to_string(),
                "-input=false".to_string(),
                "-lock=false".to_string(),
            ]
        }
        TofuPlanIntent::Plan => vec!["plan".to_string(), "-input=false".to_string()],
        TofuPlanIntent::Apply => vec!["apply".to_string(), "-input=false".to_string()],
        TofuPlanIntent::Destroy => unreachable!("destroy already rejected"),
    };
    for target in &targets {
        args.push(format!("-target={target}"));
    }

    Ok(TofuTargetSelection {
        unit_class,
        intent,
        targets,
        args,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const SHA_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const SHA_C: &str = "cccccccccccccccccccccccccccccccccccccccc";

    fn bindings(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|s| (*s).to_string()).collect()
    }

    fn base_plan(mode: DeployMode, previous: Option<&str>) -> CfDeployPlan {
        CfDeployPlan {
            unit: UnitName::new("id-hosted-worker").unwrap(),
            expected_sha: Sha::full(SHA_A).unwrap(),
            mode,
            tag_source: TagSource::Gha,
            required_bindings: bindings(&["DB", "API_TOKEN"]),
            previous_version: previous.map(|s| VersionId::parse(s).unwrap()),
        }
    }

    fn retained(
        id: &str,
        sha: &str,
        generation: u64,
        deployable: bool,
        b: &[&str],
    ) -> RetainedVersion {
        RetainedVersion {
            version_id: VersionId::parse(id).unwrap(),
            sha: Sha::full(sha).unwrap(),
            generation,
            deployable,
            bindings: bindings(b),
        }
    }

    #[test]
    fn oracle_cf_versions_happy_path() {
        let mut m = CfDeployMachine::new(base_plan(DeployMode::VersionsFlow, Some("ver-prev")))
            .expect("oracle: cf-versions-happy-path valid plan");
        assert_eq!(m.state(), &CfDeployState::Planned);

        let st = m
            .upload(
                "ver-new-1",
                0,
                true,
                &bindings(&["DB", "API_TOKEN", "EXTRA"]),
            )
            .expect("oracle: cf-versions-happy-path upload at 0%");
        assert_eq!(
            st,
            &CfDeployState::Uploaded {
                version_id: VersionId::parse("ver-new-1").unwrap()
            }
        );

        let st = m
            .verify_version_gate("ver-new-1", SHA_A, 0)
            .expect("oracle: cf-versions-happy-path exact-SHA /version gate");
        assert_eq!(
            st,
            &CfDeployState::Verified {
                version_id: VersionId::parse("ver-new-1").unwrap(),
                reported_sha: Sha::full(SHA_A).unwrap(),
            }
        );

        let st = m
            .promote("ver-new-1", 100, "ver-new-1", 100, true)
            .expect("oracle: cf-versions-happy-path promote to 100%");
        assert_eq!(
            st,
            &CfDeployState::Promoted {
                version_id: VersionId::parse("ver-new-1").unwrap()
            }
        );

        assert_eq!(
            m.history().len(),
            3,
            "oracle: cf-versions-happy-path audit length"
        );
        assert_eq!(m.history()[0].event, "upload");
        assert_eq!(m.history()[1].event, "verify_version_gate");
        assert_eq!(m.history()[2].event, "promote");
    }

    #[test]
    fn oracle_cf_versions_tag_and_message_format() {
        let plan = base_plan(DeployMode::VersionsFlow, Some("ver-prev"));
        assert_eq!(
            plan.version_tag().unwrap(),
            "gha-aaaaaaaaaaaa",
            "oracle: cf-versions-tag-format gha prefix + sha12"
        );
        assert_eq!(
            format_version_tag(TagSource::Git, &Sha::full(SHA_B).unwrap()).unwrap(),
            "git-bbbbbbbbbbbb",
            "oracle: cf-versions-tag-format git prefix + sha12"
        );
        assert_eq!(
            plan.version_message(Some("slice 1")).unwrap(),
            format!("deploy {SHA_A} slice 1"),
            "oracle: cf-versions-tag-format message carries full sha"
        );
    }

    #[test]
    fn oracle_cf_versions_control_chars_rejected_in_reason_and_note() {
        let bad_inputs = [
            "line1\nline2",
            "ok\r",
            "ok\0nul",
            "\x1b[31mred",
            "tab\there",
            "ok\n--force\0",
            "\x7fdel",
        ];

        for bad in bad_inputs {
            assert_eq!(
                format_version_message(&Sha::full(SHA_A).unwrap(), Some(bad)),
                Err(CfVersionError::ControlCharacter { field: "note" }),
                "oracle: cf-versions-control-chars note must reject {bad:?}"
            );

            let mut m = CfDeployMachine::new(base_plan(DeployMode::VersionsFlow, Some("ver-prev")))
                .unwrap();
            let before = m.clone();
            assert_eq!(
                m.abort(bad),
                Err(CfVersionError::ControlCharacter { field: "reason" }),
                "oracle: cf-versions-control-chars abort reason must reject {bad:?}"
            );
            assert_eq!(m, before);

            m.upload("ver-new", 0, true, &bindings(&["DB", "API_TOKEN"]))
                .unwrap();
            let before_uploaded = m.clone();
            let candidates = vec![retained("ver-prev", SHA_B, 1, true, &["DB", "API_TOKEN"])];
            assert_eq!(
                m.restore(&candidates, bad),
                Err(CfVersionError::ControlCharacter { field: "reason" }),
                "oracle: cf-versions-control-chars restore reason must reject {bad:?}"
            );
            assert_eq!(m, before_uploaded);
        }
    }

    #[test]
    fn oracle_cf_versions_no_promote_without_verify() {
        let mut m = CfDeployMachine::new(base_plan(DeployMode::VersionsFlow, Some("ver-prev")))
            .expect("valid plan");
        let before = m.clone();
        assert!(matches!(
            m.promote("ver-1", 100, "ver-1", 100, true),
            Err(CfVersionError::InvalidTransition {
                from: "planned",
                event: "promote"
            })
        ));
        assert_eq!(
            m, before,
            "oracle: cf-versions-no-promote-without-verify atomic"
        );

        m.upload("ver-1", 0, true, &bindings(&["DB", "API_TOKEN"]))
            .unwrap();
        let before_uploaded = m.clone();
        assert!(matches!(
            m.promote("ver-1", 100, "ver-1", 100, true),
            Err(CfVersionError::InvalidTransition {
                from: "uploaded",
                event: "promote"
            })
        ));
        assert_eq!(
            m, before_uploaded,
            "oracle: cf-versions-no-promote-without-verify refuses uploaded->promoted"
        );
    }

    #[test]
    fn oracle_cf_versions_sha_gate_strict() {
        let mut m = CfDeployMachine::new(base_plan(DeployMode::VersionsFlow, Some("ver-prev")))
            .expect("valid plan");
        m.upload("ver-1", 0, true, &bindings(&["DB", "API_TOKEN"]))
            .unwrap();
        let before = m.clone();

        for bad in [
            "",
            "not-a-sha",
            "aaaaaaaaaaaa",
            "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
            "gggggggggggggggggggggggggggggggggggggggg",
            &format!("{SHA_A} "),
        ] {
            assert!(
                matches!(
                    m.verify_version_gate("ver-1", bad, 0),
                    Err(CfVersionError::InvalidSha(_))
                ),
                "oracle: cf-versions-sha-gate-strict must reject invalid sha {bad:?}"
            );
            assert_eq!(m, before);
        }

        assert!(matches!(
            m.verify_version_gate("ver-1", SHA_B, 0),
            Err(CfVersionError::ShaMismatch { .. })
        ));
        assert_eq!(
            m, before,
            "oracle: cf-versions-sha-gate-strict keeps state unchanged on mismatch"
        );
    }

    #[test]
    fn oracle_cf_versions_deployable_and_bindings_precheck() {
        let mut m = CfDeployMachine::new(base_plan(DeployMode::VersionsFlow, Some("ver-prev")))
            .expect("valid plan");
        assert!(matches!(
            m.upload("ver-1", 0, false, &bindings(&["DB", "API_TOKEN"])),
            Err(CfVersionError::NotDeployable { .. })
        ));
        assert!(matches!(
            m.upload("ver-1", 0, true, &bindings(&["DB"])),
            Err(CfVersionError::MissingBindings { missing, .. }) if missing == vec!["API_TOKEN".to_string()]
        ));
        assert_eq!(
            m.state(),
            &CfDeployState::Planned,
            "oracle: cf-versions-deployable-and-bindings-precheck atomic"
        );
    }

    #[test]
    fn oracle_cf_versions_invalid_version_id_rejected() {
        for bad in [
            "",
            " ",
            "-",
            "-x",
            "--help",
            "--version",
            "ver 1",
            "ver;rm -rf /",
            "ver/1",
            "../escape",
            "ver$(id)",
            "ver\n1",
            &"a".repeat(MAX_VERSION_ID_LEN + 1),
        ] {
            assert!(
                matches!(
                    VersionId::parse(bad),
                    Err(CfVersionError::InvalidVersionId(_))
                ),
                "oracle: cf-versions-invalid-version-id must reject {bad:?}"
            );
            let encoded = serde_json::to_string(bad).unwrap();
            assert!(
                serde_json::from_str::<VersionId>(&encoded).is_err(),
                "oracle: cf-versions-invalid-version-id serde must reject {bad:?}"
            );
        }
        assert!(serde_json::from_str::<VersionId>("\"bad;id\\n\"").is_err());
        assert!(serde_json::from_str::<VersionId>("\"--help\"").is_err());
        assert!(VersionId::parse("12345678-1234-4321-8765-1234567890ab").is_ok());
        assert_eq!(
            serde_json::from_str::<VersionId>("\"12345678-1234-4321-8765-1234567890ab\"")
                .unwrap()
                .as_str(),
            "12345678-1234-4321-8765-1234567890ab"
        );
    }

    #[test]
    fn oracle_cf_versions_bootstrap_exception_guarded() {
        // Forbidden when an existing version exists.
        assert!(matches!(
            CfDeployMachine::new(base_plan(DeployMode::BootstrapFirstDeploy, Some("ver-old"))),
            Err(CfVersionError::BootstrapNotAllowedWithExistingVersion { .. })
        ));

        // Forbidden when plan mode is VersionsFlow.
        let mut std_m = CfDeployMachine::new(base_plan(DeployMode::VersionsFlow, None)).unwrap();
        assert!(matches!(
            std_m.bootstrap_first_deploy("ver-1", SHA_A, true, &bindings(&["DB", "API_TOKEN"])),
            Err(CfVersionError::BootstrapModeRequired)
        ));

        // Allowed when mode is BootstrapFirstDeploy and no previous version exists,
        // still enforcing exact-SHA gate + bindings + healthz.
        let mut m = CfDeployMachine::new(base_plan(DeployMode::BootstrapFirstDeploy, None))
            .expect("oracle: cf-versions-bootstrap-exception-guarded allowed");
        assert!(matches!(
            m.bootstrap_first_deploy("ver-1", SHA_B, true, &bindings(&["DB", "API_TOKEN"])),
            Err(CfVersionError::ShaMismatch { .. })
        ));
        assert!(matches!(
            m.bootstrap_first_deploy("ver-1", SHA_A, false, &bindings(&["DB", "API_TOKEN"])),
            Err(CfVersionError::HealthCheckFailed { .. })
        ));
        let st = m
            .bootstrap_first_deploy("ver-1", SHA_A, true, &bindings(&["DB", "API_TOKEN"]))
            .expect("oracle: cf-versions-bootstrap-exception-guarded succeeds");
        assert_eq!(
            st,
            &CfDeployState::Promoted {
                version_id: VersionId::parse("ver-1").unwrap()
            }
        );
        assert!(m.history().iter().all(|h| h.bootstrap_exception));
        assert!(
            m.history()
                .iter()
                .any(|h| h.to == "verified" && h.reported_sha == Some(Sha::full(SHA_A).unwrap())),
            "oracle: cf-versions-bootstrap-exception-guarded records verified SHA gate"
        );
    }

    #[test]
    fn oracle_cf_versions_restore_after_promote_and_terminal_locks() {
        let mut m = CfDeployMachine::new(base_plan(DeployMode::VersionsFlow, Some("ver-prev")))
            .expect("valid plan");
        m.upload("ver-new", 0, true, &bindings(&["DB", "API_TOKEN"]))
            .unwrap();
        m.verify_version_gate("ver-new", SHA_A, 0).unwrap();
        m.promote("ver-new", 100, "ver-new", 100, true).unwrap();

        // Abort is forbidden after promotion; must use restore.
        assert!(matches!(
            m.abort("changed mind"),
            Err(CfVersionError::InvalidTransition {
                from: "promoted",
                event: "abort"
            })
        ));

        let candidates = vec![
            retained("ver-new", SHA_A, 3, true, &["DB", "API_TOKEN"]),
            retained("ver-prev", SHA_B, 2, true, &["DB", "API_TOKEN"]),
            retained("ver-old", SHA_C, 1, true, &["DB", "API_TOKEN"]),
        ];
        let to = m
            .restore(&candidates, "post-promote smoke failure")
            .expect("oracle: cf-versions-restore-from-post-promote-failure");
        assert_eq!(to.as_str(), "ver-prev");
        assert!(m.state().is_terminal());

        let terminal_snapshot = m.clone();
        assert!(
            m.upload("ver-x", 0, true, &bindings(&["DB", "API_TOKEN"]))
                .is_err()
        );
        assert!(m.restore(&candidates, "again").is_err());
        assert!(m.abort("again").is_err());
        assert_eq!(
            m, terminal_snapshot,
            "oracle: cf-versions-restore-from-post-promote-failure terminal immutable"
        );
    }

    #[test]
    fn oracle_cf_versions_rollback_disqualifies_conflicting_duplicates() {
        let req = bindings(&["DB"]);
        let prev = VersionId::parse("ver-a").unwrap();

        // Conflicting generation AND sha for ver-a disqualifies ver-a (even when preferred).
        let mut conflicting_both = vec![
            retained("ver-a", SHA_B, 10, true, &["DB"]),
            retained("ver-a", SHA_C, 1, true, &["DB"]),
            retained("ver-b", SHA_B, 5, true, &["DB"]),
        ];
        assert_eq!(
            select_rollback_target(&conflicting_both, None, Some(&prev), &req),
            Ok(VersionId::parse("ver-b").unwrap()),
            "oracle: cf-versions-rollback-conflicting-duplicates forward"
        );
        conflicting_both.reverse();
        assert_eq!(
            select_rollback_target(&conflicting_both, None, Some(&prev), &req),
            Ok(VersionId::parse("ver-b").unwrap()),
            "oracle: cf-versions-rollback-conflicting-duplicates reversed"
        );

        // Conflicting generation only.
        let conflicting_gen = vec![
            retained("ver-a", SHA_B, 10, true, &["DB"]),
            retained("ver-a", SHA_B, 9, true, &["DB"]),
        ];
        assert_eq!(
            select_rollback_target(&conflicting_gen, None, Some(&prev), &req),
            Err(CfVersionError::NoRollbackTarget)
        );

        // Conflicting sha only.
        let conflicting_sha = vec![
            retained("ver-a", SHA_B, 10, true, &["DB"]),
            retained("ver-a", SHA_C, 10, true, &["DB"]),
        ];
        assert_eq!(
            select_rollback_target(&conflicting_sha, None, Some(&prev), &req),
            Err(CfVersionError::NoRollbackTarget)
        );

        // Identical duplicate records remain eligible.
        let identical = vec![
            retained("ver-a", SHA_B, 10, true, &["DB"]),
            retained("ver-a", SHA_B, 10, true, &["DB"]),
        ];
        assert_eq!(
            select_rollback_target(&identical, None, None, &req),
            Ok(VersionId::parse("ver-a").unwrap())
        );
    }

    #[test]
    fn oracle_cf_versions_promote_checks_traffic_and_healthz() {
        let mut m = CfDeployMachine::new(base_plan(DeployMode::VersionsFlow, Some("ver-prev")))
            .expect("valid plan");
        m.upload("ver-new", 0, true, &bindings(&["DB", "API_TOKEN"]))
            .unwrap();
        m.verify_version_gate("ver-new", SHA_A, 0).unwrap();
        let before = m.clone();

        assert!(matches!(
            m.promote("ver-new", 50, "ver-new", 50, true),
            Err(CfVersionError::InvalidPromotionTraffic { got: 50 })
        ));
        assert!(matches!(
            m.promote("ver-new", 100, "ver-prev", 100, true),
            Err(CfVersionError::ActiveTrafficMismatch { .. })
        ));
        assert!(matches!(
            m.promote("ver-new", 100, "ver-new", 90, true),
            Err(CfVersionError::ActiveTrafficMismatch { .. })
        ));
        assert!(matches!(
            m.promote("ver-new", 100, "ver-new", 100, false),
            Err(CfVersionError::HealthCheckFailed { .. })
        ));
        assert_eq!(
            m, before,
            "oracle: cf-versions-promote-guards leaves Verified unchanged on refusal"
        );
    }

    #[test]
    fn oracle_tofu_target_rejects_injection_and_duplicates() {
        for bad in [
            "",
            "-target=evil",
            "1abc",
            "UpperCase",
            "foo;id",
            "foo|cat",
            "foo&bar",
            "foo$(whoami)",
            "foo`id`",
            "foo bar",
            "foo\nbar",
            "foo.bar",
            "foo/bar",
            "foo\\bar",
            "foo\"bar",
            "foo'bar",
            "foo[0]",
            "foo*",
            "foo?",
            "foo#comment",
            &"x".repeat(MAX_TOFU_IDENT_LEN + 1),
        ] {
            let desc = TofuResourceDescriptor {
                kind: TofuResourceKind::D1,
                name: bad.to_string(),
                module_path: None,
            };
            assert!(
                select_tofu_targets(UnitClass::Cloudflare, TofuPlanIntent::DryRunPlan, &[desc])
                    .is_err(),
                "oracle: tofu-target-rejects-injection must reject name {bad:?}"
            );
        }

        let seg_17 = vec!["a"; MAX_MODULE_PATH_SEGMENTS + 1].join(".");
        let seg_500 = vec!["a"; 500].join(".");
        let too_long_few_segs = vec!["a".repeat(60); 5].join(".");
        for bad_mod in [
            "",
            ".a",
            "a.",
            "a..b",
            "a;b",
            "a[0]",
            "Upper",
            "-flag",
            seg_17.as_str(),
            seg_500.as_str(),
            too_long_few_segs.as_str(),
        ] {
            let desc = TofuResourceDescriptor {
                kind: TofuResourceKind::R2,
                name: "bucket".to_string(),
                module_path: Some(bad_mod.to_string()),
            };
            assert!(
                matches!(
                    select_tofu_targets(UnitClass::Cloudflare, TofuPlanIntent::DryRunPlan, &[desc]),
                    Err(CfVersionError::InvalidModulePath(_))
                ),
                "oracle: tofu-target-rejects-injection must reject module path len={}",
                bad_mod.len()
            );
        }

        // Durable Object namespaces have no standalone resource type in cloudflare ~> 5.0.
        for bad_kind in [
            "s3_bucket",
            "do",
            "durable_object",
            "cloudflare_workers_durable_object_namespace",
        ] {
            assert!(
                matches!(
                    TofuResourceDescriptor::from_raw(bad_kind, "data", None),
                    Err(CfVersionError::InvalidResourceKind(_))
                ),
                "oracle: tofu-target-rejects-unsupported-kind must reject {bad_kind:?}"
            );
        }

        let d1 = TofuResourceDescriptor::from_raw("d1", "app_db", None).unwrap();
        assert!(matches!(
            select_tofu_targets(
                UnitClass::Cloudflare,
                TofuPlanIntent::DryRunPlan,
                &[d1.clone(), d1]
            ),
            Err(CfVersionError::DuplicateTarget(_))
        ));
    }

    #[test]
    fn oracle_tofu_target_rejects_non_cf_and_destroy() {
        let d1 = TofuResourceDescriptor::from_raw("d1", "app_db", None).unwrap();
        for class in [
            UnitClass::Systemd,
            UnitClass::Launchd,
            UnitClass::Sandbox,
            UnitClass::Container,
        ] {
            assert!(matches!(
                select_tofu_targets(class, TofuPlanIntent::DryRunPlan, std::slice::from_ref(&d1)),
                Err(CfVersionError::UnsupportedUnitClass { .. })
            ));
        }
        assert!(matches!(
            select_tofu_targets(
                UnitClass::Cloudflare,
                TofuPlanIntent::Destroy,
                std::slice::from_ref(&d1)
            ),
            Err(CfVersionError::TeardownDisallowed)
        ));
        assert!(matches!(
            select_tofu_targets(UnitClass::Cloudflare, TofuPlanIntent::DryRunPlan, &[]),
            Err(CfVersionError::EmptyTargetSet)
        ));
        assert!(TofuResourceKind::D1.is_data_bearing());
        assert!(TofuResourceKind::R2.is_data_bearing());
        assert!(TofuResourceKind::Kv.is_data_bearing());
        assert!(!TofuResourceKind::Worker.is_data_bearing());
    }

    #[test]
    fn oracle_cf_versions_serde_roundtrip() {
        let plan = base_plan(DeployMode::VersionsFlow, Some("ver-prev"));
        let json = serde_json::to_string(&plan).unwrap();
        let back: CfDeployPlan = serde_json::from_str(&json).unwrap();
        assert_eq!(back, plan, "oracle: cf-versions-serde-roundtrip plan");

        let state = CfDeployState::Verified {
            version_id: VersionId::parse("ver-1").unwrap(),
            reported_sha: Sha::full(SHA_A).unwrap(),
        };
        let state_json = serde_json::to_string(&state).unwrap();
        let state_back: CfDeployState = serde_json::from_str(&state_json).unwrap();
        assert_eq!(
            state_back, state,
            "oracle: cf-versions-serde-roundtrip state"
        );

        let sel = select_tofu_targets(
            UnitClass::Cloudflare,
            TofuPlanIntent::DryRunPlan,
            &[
                TofuResourceDescriptor::from_raw("worker", "edge", None).unwrap(),
                TofuResourceDescriptor::from_raw("d1", "state", Some("core.db".to_string()))
                    .unwrap(),
            ],
        )
        .unwrap();
        let sel_json = serde_json::to_string(&sel).unwrap();
        let sel_back: TofuTargetSelection = serde_json::from_str(&sel_json).unwrap();
        assert_eq!(
            sel_back, sel,
            "oracle: cf-versions-serde-roundtrip tofu selection"
        );
        assert_eq!(
            sel.args,
            vec![
                "plan",
                "-input=false",
                "-lock=false",
                "-target=cloudflare_workers_script.edge",
                "-target=module.core.module.db.cloudflare_d1_database.state",
            ]
        );
    }

    // -----------------------------------------------------------------------
    // Property-based tests (proptest)
    // -----------------------------------------------------------------------

    fn arb_event() -> impl Strategy<Value = CfDeployEvent> {
        let arb_vid = prop_oneof![
            Just("ver-new".to_string()),
            Just("ver-other".to_string()),
            Just("".to_string()),
            Just("bad;id".to_string()),
        ];
        let arb_sha = prop_oneof![
            Just(SHA_A.to_string()),
            Just(SHA_B.to_string()),
            Just("not-hex".to_string()),
        ];
        let arb_bindings = prop_oneof![
            Just(bindings(&["DB", "API_TOKEN"])),
            Just(bindings(&["DB"])),
            Just(BTreeSet::new()),
        ];
        prop_oneof![
            (
                arb_vid.clone(),
                0u8..=100,
                any::<bool>(),
                arb_bindings.clone()
            )
                .prop_map(|(version_id, staged_traffic_pct, deployable, bindings)| {
                    CfDeployEvent::Upload {
                        version_id,
                        staged_traffic_pct,
                        deployable,
                        bindings,
                    }
                }),
            (arb_vid.clone(), arb_sha.clone(), 0u8..=100).prop_map(
                |(version_id, reported_sha, observed_traffic_pct)| {
                    CfDeployEvent::VerifyVersionGate {
                        version_id,
                        reported_sha,
                        observed_traffic_pct,
                    }
                }
            ),
            (
                arb_vid.clone(),
                prop_oneof![Just(0u8), Just(50u8), Just(100u8)],
                arb_vid.clone(),
                prop_oneof![Just(0u8), Just(50u8), Just(100u8)],
                any::<bool>(),
            )
                .prop_map(
                    |(
                        version_id,
                        target_traffic_pct,
                        active_version_after,
                        active_traffic_pct_after,
                        healthz_ok,
                    )| CfDeployEvent::Promote {
                        version_id,
                        target_traffic_pct,
                        active_version_after,
                        active_traffic_pct_after,
                        healthz_ok,
                    }
                ),
            (arb_vid, arb_sha, any::<bool>(), arb_bindings).prop_map(
                |(version_id, reported_sha, healthz_ok, bindings)| {
                    CfDeployEvent::BootstrapFirstDeploy {
                        version_id,
                        reported_sha,
                        healthz_ok,
                        bindings,
                    }
                }
            ),
            prop_oneof![
                Just(vec![retained(
                    "ver-prev",
                    SHA_B,
                    1,
                    true,
                    &["DB", "API_TOKEN"]
                )]),
                Just(vec![retained(
                    "ver-prev",
                    SHA_B,
                    1,
                    false,
                    &["DB", "API_TOKEN"]
                )]),
                Just(Vec::new()),
            ]
            .prop_map(|candidates| CfDeployEvent::Restore {
                candidates,
                reason: "rollback".to_string(),
            }),
            prop_oneof![Just("abort reason".to_string()), Just("  ".to_string())]
                .prop_map(|reason| CfDeployEvent::Abort { reason }),
        ]
    }

    fn arb_tofu_kind() -> impl Strategy<Value = TofuResourceKind> {
        prop_oneof![
            Just(TofuResourceKind::D1),
            Just(TofuResourceKind::R2),
            Just(TofuResourceKind::Kv),
            Just(TofuResourceKind::Worker),
        ]
    }

    fn arb_tofu_ident() -> impl Strategy<Value = String> {
        "[a-z][a-z0-9_-]{0,12}".prop_map(|s| s)
    }

    proptest! {
        #[test]
        fn oracle_cf_versions_zero_pct_staging(pct in 1u8..=255) {
            let mut m = CfDeployMachine::new(base_plan(DeployMode::VersionsFlow, Some("ver-prev")))
                .unwrap();
            prop_assert_eq!(
                m.upload("ver-new", pct, true, &bindings(&["DB", "API_TOKEN"])),
                Err(CfVersionError::NonZeroInitialTraffic { got: pct }),
                "oracle: cf-versions-zero-pct-staging upload must reject pct={}",
                pct
            );
            m.upload("ver-new", 0, true, &bindings(&["DB", "API_TOKEN"])).unwrap();
            prop_assert_eq!(
                m.verify_version_gate("ver-new", SHA_A, pct),
                Err(CfVersionError::NonZeroInitialTraffic { got: pct }),
                "oracle: cf-versions-zero-pct-staging verify must reject pct={}",
                pct
            );
        }

        #[test]
        fn oracle_cf_versions_machine_invariants(
            events in prop::collection::vec(arb_event(), 0..20),
            bootstrap in any::<bool>(),
        ) {
            let plan = if bootstrap {
                base_plan(DeployMode::BootstrapFirstDeploy, None)
            } else {
                base_plan(DeployMode::VersionsFlow, Some("ver-prev"))
            };
            let expected_sha = plan.expected_sha.clone();
            let mut m = CfDeployMachine::new(plan).unwrap();

            for ev in events {
                let before_state = m.state().clone();
                let before_history = m.history().to_vec();
                let was_terminal = before_state.is_terminal();

                match m.step(ev) {
                    Ok(_) => {
                        prop_assert!(
                            !was_terminal,
                            "oracle: cf-versions-out-of-order-and-atomic-rejection terminal state must reject all events"
                        );
                        if let CfDeployState::Promoted { version_id } = m.state() {
                            prop_assert!(
                                m.history().iter().any(|rec| {
                                    rec.to == "verified"
                                        && rec.version_id.as_ref() == Some(version_id)
                                        && rec.reported_sha.as_ref() == Some(&expected_sha)
                                }),
                                "oracle: cf-versions-no-promote-without-verify reached Promoted without exact-SHA verification"
                            );
                        }
                    }
                    Err(_) => {
                        prop_assert_eq!(
                            m.state(),
                            &before_state,
                            "oracle: cf-versions-out-of-order-and-atomic-rejection state mutated on error"
                        );
                        prop_assert_eq!(
                            m.history(),
                            before_history.as_slice(),
                            "oracle: cf-versions-out-of-order-and-atomic-rejection history mutated on error"
                        );
                    }
                }
            }
        }

        #[test]
        fn oracle_cf_versions_rollback_determinism(
            specs in prop::collection::vec(
                (1u8..=8, 0u64..=10, any::<bool>(), any::<bool>(), any::<bool>()),
                1..=8
            )
        ) {
            let mut candidates: Vec<RetainedVersion> = specs
                .into_iter()
                .map(|(id_num, generation, deployable, has_token, alt_sha)| {
                    let b: &[&str] = if has_token { &["DB", "API_TOKEN"] } else { &["DB"] };
                    let sha = if alt_sha { SHA_C } else { SHA_B };
                    retained(&format!("ver-{id_num}"), sha, generation, deployable, b)
                })
                .collect();
            let failed = VersionId::parse("ver-1").unwrap();
            let req = bindings(&["DB", "API_TOKEN"]);

            let first = select_rollback_target(&candidates, Some(&failed), None, &req);
            if let Ok(ref chosen) = first {
                prop_assert_ne!(
                    chosen, &failed,
                    "oracle: cf-versions-rollback-determinism never selects failed candidate"
                );
                let matching: Vec<&RetainedVersion> = candidates
                    .iter()
                    .filter(|c| &c.version_id == chosen)
                    .collect();
                prop_assert!(!matching.is_empty());
                prop_assert!(matching.iter().all(|c| c.deployable));
                prop_assert!(
                    matching
                        .iter()
                        .all(|c| req.iter().all(|b| c.bindings.contains(b)))
                );
                let first_gen = matching[0].generation;
                let first_sha = &matching[0].sha;
                prop_assert!(
                    matching
                        .iter()
                        .all(|c| c.generation == first_gen && &c.sha == first_sha),
                    "oracle: cf-versions-rollback-determinism never selects conflicting duplicate generation/sha"
                );
            } else {
                // Every non-failed candidate must either be ineligible or have conflicting duplicates.
                let mut grouped: BTreeMap<&VersionId, Vec<&RetainedVersion>> = BTreeMap::new();
                for c in &candidates {
                    if c.version_id != failed {
                        grouped.entry(&c.version_id).or_default().push(c);
                    }
                }
                for group in grouped.values() {
                    let all_eligible = group.iter().all(|c| {
                        c.deployable
                            && c.sha.is_full()
                            && req.iter().all(|b| c.bindings.contains(b))
                    });
                    let consistent = group
                        .iter()
                        .all(|c| c.generation == group[0].generation && c.sha == group[0].sha);
                    prop_assert!(!(all_eligible && consistent));
                }
            }

            // Reversing order must yield identical selection.
            candidates.reverse();
            let reversed = select_rollback_target(&candidates, Some(&failed), None, &req);
            prop_assert_eq!(
                first, reversed,
                "oracle: cf-versions-rollback-determinism must be permutation-invariant"
            );
        }

        #[test]
        fn oracle_tofu_target_deterministic_sorted(
            raw_items in prop::collection::btree_map(
                (arb_tofu_kind(), arb_tofu_ident()),
                prop::option::of(arb_tofu_ident()),
                1..=8,
            )
        ) {
            let mut descriptors: Vec<TofuResourceDescriptor> = raw_items
                .into_iter()
                .map(|((kind, name), module_path)| TofuResourceDescriptor {
                    kind,
                    name,
                    module_path,
                })
                .collect();
            let forward = select_tofu_targets(
                UnitClass::Cloudflare,
                TofuPlanIntent::DryRunPlan,
                &descriptors,
            )
            .expect("oracle: tofu-target-deterministic-sorted valid set");

            descriptors.reverse();
            let backward = select_tofu_targets(
                UnitClass::Cloudflare,
                TofuPlanIntent::DryRunPlan,
                &descriptors,
            )
            .expect("oracle: tofu-target-deterministic-sorted valid reversed set");

            prop_assert_eq!(
                &forward, &backward,
                "oracle: tofu-target-deterministic-sorted permutation-invariant"
            );
            let mut sorted = forward.targets.clone();
            sorted.sort();
            prop_assert_eq!(
                forward.targets, sorted,
                "oracle: tofu-target-deterministic-sorted targets strictly sorted"
            );
        }
    }

    #[test]
    fn select_rollback_target_rejects_invalid_bindings_and_divergent_duplicates() {
        let sha = parse_commit_sha("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa").unwrap();
        let v1 = VersionId::parse("ver-1").unwrap();
        let bad_req = BTreeSet::from(["BAD BINDING".to_string()]);
        assert!(matches!(
            select_rollback_target(&[], None, None, &bad_req),
            Err(CfVersionError::InvalidBindingName(_))
        ));

        let req = BTreeSet::from(["KV".to_string()]);
        let divergent = vec![
            RetainedVersion {
                version_id: v1.clone(),
                sha: sha.clone(),
                generation: 5,
                deployable: true,
                bindings: BTreeSet::from(["KV".to_string()]),
            },
            RetainedVersion {
                version_id: v1,
                sha,
                generation: 5,
                deployable: true,
                bindings: BTreeSet::from(["KV".to_string(), "D1".to_string()]),
            },
        ];
        assert_eq!(
            select_rollback_target(&divergent, None, None, &req),
            Err(CfVersionError::NoRollbackTarget)
        );
    }
}
