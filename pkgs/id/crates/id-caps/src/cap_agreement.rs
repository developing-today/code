//! Session capability agreement, shortfall remediation, and agreement diffing
//! (`IDEA-0583` & `IDEA-0651`, Track D §5 & Reflection Memo §3).
//!
//! This module builds directly atop [`crate::cap_expr`] without bloating
//! `cap_expr.rs`:
//!
//! 1. **`IDEA-0583` (`SessionCapabilityAgreement` & `PreflightRefusal`):**
//!    - Deterministically binds `(world_id, release_digest, client_platform,
//!      granted, optional_status, active_specializations, server_bundle_hash,
//!      agreed_at_seq, outcome_digest)` into a domain-separated canonical
//!      BLAKE3 digest (`agreement_hash`) confirmed symmetrically between client
//!      and server (`matches_peer`).
//!    - Models live inspection (`SessionCapInspection`) failing closed if any
//!      invoked capability is absent from `agreement.granted`.
//!    - Bridges directly into `#12921` [`crate::cap_baseline::CapBaseline`]
//!      and [`crate::cap_diff`] disclosure classes.
//!    - Maps every [`ShortfallNode`] exhaustively into actionable
//!      [`ShortfallRemediation`] guidance.
//! 2. **`IDEA-0651` (`AgreementDiff` & `SilentNarrowingPolicy`):**
//!    - Computes structural diffs across [`SessionCapabilityAgreement`] pairs
//!      and optional [`CapRequirementsDoc`] pairs using the exact Track D §3.3
//!      parameter subsumption lattice (including `time.tick.min_interval_ms`
//!      lower-bound inversion and fail-closed `Sideways` on unknown keys).
//!    - Auto-approves equivalent or strictly narrowed agreements (marking
//!      `must_rebaseline: true` per `#5959 §5 path 4`) while forcing explicit
//!      re-consent on any widening, new required clause, optional-to-required
//!      promotion, `Prefer` fallback-priority inversion, compound escalation,
//!      or invalid agreement digest.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::cap_baseline::{CapBaseline, ConnectVerdict, evaluate_connect};
use crate::cap_diff::{CapDiff, compare, message_set};
use crate::cap_expr::{
    CapExpr, CapRequirementsDoc, EvalOutcome, NarrowedCapGrant, OptionalResolution, ParamVal,
    ShortfallNode, ShortfallReason, collect_referenced_caps, to_hex, write_bytes, write_len,
    write_params, write_str,
};
use crate::http_fetch_url::validate_http_fetch_entry;
use crate::specialization::{DivergenceSeverity, SpecializationPreflight};
use crate::world_caps::ProviderRegistry;

/// Current schema version for [`SessionCapabilityAgreement`].
pub const SESSION_AGREEMENT_SCHEMA_VERSION: u32 = 1;

/// Domain separation prefix for [`SessionCapabilityAgreement::agreement_hash`].
const SESSION_AGREEMENT_DOMAIN: &[u8] = b"id.session-cap-agreement.v1\0";

// ---------------------------------------------------------------------------
// IDEA-0583: SessionCapabilityAgreement, Peer Verification & Live Inspection
// ---------------------------------------------------------------------------

/// Mutually inspectable, BLAKE3-hashed capability agreement established at
/// pre-flight and confirmed in `JoinOk` (`IDEA-0583`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionCapabilityAgreement {
    /// Agreement schema version; must equal [`SESSION_AGREEMENT_SCHEMA_VERSION`].
    pub schema_version: u32,
    /// Stable identifier of the target world.
    pub world_id: String,
    /// Content-addressed release digest bound into the agreement.
    pub release_digest: String,
    /// Client platform identifier evaluated during pre-flight.
    pub client_platform: String,
    /// Effective narrowed capability grants (required + granted optionals).
    pub granted: BTreeMap<String, NarrowedCapGrant>,
    /// Resolution record for every optional clause in declaration order.
    pub optional_status: Vec<OptionalResolution>,
    /// Active specialization IDs agreed for `client_platform` (sorted/deduped).
    pub active_specializations: Vec<String>,
    /// Optional BLAKE3/SHA-256 hash of the host capability-bundle receipt.
    pub server_bundle_hash: Option<[u8; 32]>,
    /// Journal or session sequence number at which this agreement was established.
    pub agreed_at_seq: u64,
    /// Underlying [`EvalOutcome::Satisfied`] digest from `cap_expr`.
    pub outcome_digest: [u8; 32],
    /// Domain-separated BLAKE3 digest over [`Self::canonical_bytes`].
    pub agreement_hash: [u8; 32],
}

/// Errors returned when constructing a [`SessionCapabilityAgreement`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionAgreementError {
    /// A required identifier field was empty or whitespace-only.
    EmptyField {
        /// Name of the invalid field.
        field: &'static str,
    },
    /// Capability requirements were not satisfied; carries the structured refusal.
    Unsatisfied(Box<PreflightRefusal>),
}

impl fmt::Display for SessionAgreementError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyField { field } => {
                write!(f, "session capability agreement `{field}` cannot be empty")
            }
            Self::Unsatisfied(refusal) => {
                write!(
                    f,
                    "session capability pre-flight refused for world `{}` on `{}` ({} remediation hints)",
                    refusal.world_id,
                    refusal.client_platform,
                    refusal.remediations.len()
                )
            }
        }
    }
}

impl std::error::Error for SessionAgreementError {}

/// Failure detected when verifying a [`SessionCapabilityAgreement`]'s integrity
/// or confirming peer agreement equality (`JoinOk`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgreementVerificationError {
    /// Schema version is unsupported.
    UnsupportedSchemaVersion {
        /// Version carried by the agreement.
        found: u32,
    },
    /// A required identifier field was empty or whitespace-only.
    EmptyField {
        /// Field name.
        field: &'static str,
    },
    /// A grant map entry's key disagreed with `grant.cap`.
    GrantKeyMismatch {
        /// Map key.
        key: String,
        /// Embedded `NarrowedCapGrant::cap` value.
        grant_cap: String,
    },
    /// `active_specializations` was not canonically sorted and deduplicated.
    UncanonicalSpecializations,
    /// Recomputed BLAKE3 digest did not match `agreement_hash`.
    DigestMismatch {
        /// Hash carried by the agreement.
        claimed: [u8; 32],
        /// Hash recomputed from canonical bytes.
        expected: [u8; 32],
    },
    /// Client and server agreements disagreed during `JoinOk` confirmation.
    PeerMismatch {
        /// Local agreement digest.
        local: [u8; 32],
        /// Peer agreement digest.
        peer: [u8; 32],
    },
}

impl fmt::Display for AgreementVerificationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedSchemaVersion { found } => {
                write!(f, "unsupported session agreement schema version {found}")
            }
            Self::EmptyField { field } => {
                write!(f, "session agreement `{field}` is empty")
            }
            Self::GrantKeyMismatch { key, grant_cap } => {
                write!(
                    f,
                    "grant key `{key}` does not match grant.cap `{grant_cap}`"
                )
            }
            Self::UncanonicalSpecializations => {
                write!(
                    f,
                    "active_specializations must be canonically sorted and deduplicated"
                )
            }
            Self::DigestMismatch { claimed, expected } => {
                write!(
                    f,
                    "agreement_hash mismatch: claimed {}, expected {}",
                    to_hex(claimed),
                    to_hex(expected)
                )
            }
            Self::PeerMismatch { local, peer } => {
                write!(
                    f,
                    "peer agreement mismatch: local {}, peer {}",
                    to_hex(local),
                    to_hex(peer)
                )
            }
        }
    }
}

impl std::error::Error for AgreementVerificationError {}

/// Live `caps_inspect` snapshot binding an active [`SessionCapabilityAgreement`]
/// to observed capability invocation counts (`IDEA-0583`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionCapInspection {
    /// Active session capability agreement.
    pub agreement: SessionCapabilityAgreement,
    /// Per-capability invocation counts observed during the live session.
    pub invocation_counts: BTreeMap<String, u64>,
}

/// Error returned when a [`SessionCapInspection`] fails integrity or drift
/// verification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InspectionError {
    /// The underlying agreement failed integrity verification.
    InvalidAgreement(AgreementVerificationError),
    /// A capability absent from `agreement.granted` appeared in `invocation_counts`.
    UngrantedCapabilityInvoked {
        /// Name of the ungranted capability.
        cap: String,
    },
}

impl fmt::Display for InspectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidAgreement(err) => write!(f, "invalid session agreement: {err}"),
            Self::UngrantedCapabilityInvoked { cap } => {
                write!(
                    f,
                    "capability `{cap}` was invoked outside the active session agreement"
                )
            }
        }
    }
}

impl std::error::Error for InspectionError {}

impl SessionCapInspection {
    /// Verify that the underlying agreement is cryptographically intact AND
    /// that every invoked capability belongs to `agreement.granted`.
    pub fn verify(&self) -> Result<(), InspectionError> {
        self.agreement
            .verify_integrity()
            .map_err(InspectionError::InvalidAgreement)?;
        for cap in self.invocation_counts.keys() {
            if !self.agreement.granted.contains_key(cap) {
                return Err(InspectionError::UngrantedCapabilityInvoked { cap: cap.clone() });
            }
        }
        Ok(())
    }
}

impl SessionCapabilityAgreement {
    /// Construct a [`SessionCapabilityAgreement`] from a satisfied
    /// [`EvalOutcome`], failing closed on empty identifiers or an unsatisfied
    /// outcome.
    pub fn from_outcome(
        world_id: impl Into<String>,
        release_digest: impl Into<String>,
        client_platform: impl Into<String>,
        outcome: &EvalOutcome,
        mut active_specializations: Vec<String>,
        server_bundle_hash: Option<[u8; 32]>,
        agreed_at_seq: u64,
    ) -> Result<Self, SessionAgreementError> {
        let world_id = world_id.into();
        let release_digest = release_digest.into();
        let client_platform = client_platform.into();

        if world_id.trim().is_empty() {
            return Err(SessionAgreementError::EmptyField { field: "world_id" });
        }
        if release_digest.trim().is_empty() {
            return Err(SessionAgreementError::EmptyField {
                field: "release_digest",
            });
        }
        if client_platform.trim().is_empty() {
            return Err(SessionAgreementError::EmptyField {
                field: "client_platform",
            });
        }

        let (granted, optional_status, outcome_digest) = match outcome {
            EvalOutcome::Satisfied {
                granted,
                optional_status,
                agreement_digest,
            } => (granted.clone(), optional_status.clone(), *agreement_digest),
            EvalOutcome::Unsatisfied { shortfall } => {
                let remediations = remediate_shortfall(shortfall);
                return Err(SessionAgreementError::Unsatisfied(Box::new(
                    PreflightRefusal {
                        world_id,
                        release_digest,
                        client_platform,
                        shortfall: Some(shortfall.clone()),
                        remediations,
                        unsupported_specializations: Vec::new(),
                        scanned_uncertified: false,
                        scanned_exceeds_declared: BTreeSet::new(),
                        scanned_not_granted: BTreeSet::new(),
                    },
                )));
            }
        };

        active_specializations.sort();
        active_specializations.dedup();

        let mut agreement = Self {
            schema_version: SESSION_AGREEMENT_SCHEMA_VERSION,
            world_id,
            release_digest,
            client_platform,
            granted,
            optional_status,
            active_specializations,
            server_bundle_hash,
            agreed_at_seq,
            outcome_digest,
            agreement_hash: [0u8; 32],
        };
        agreement.agreement_hash = agreement.compute_hash();
        Ok(agreement)
    }

    /// Deterministic domain-separated, length-prefixed canonical byte encoding
    /// of every agreement field (excluding `agreement_hash` itself).
    #[must_use]
    pub fn canonical_bytes(&self) -> Vec<u8> {
        let mut buf = Vec::new();
        write_bytes(&mut buf, SESSION_AGREEMENT_DOMAIN);
        buf.extend_from_slice(&self.schema_version.to_be_bytes());
        write_str(&mut buf, &self.world_id);
        write_str(&mut buf, &self.release_digest);
        write_str(&mut buf, &self.client_platform);

        write_len(&mut buf, self.granted.len());
        for (key, grant) in &self.granted {
            write_str(&mut buf, key);
            write_str(&mut buf, &grant.cap);
            write_params(&mut buf, &grant.params);
        }

        write_len(&mut buf, self.optional_status.len());
        for opt in &self.optional_status {
            write_str(&mut buf, &opt.id);
            buf.push(u8::from(opt.granted));
            write_len(&mut buf, opt.grants.len());
            for (cap, grant) in &opt.grants {
                write_str(&mut buf, cap);
                write_str(&mut buf, &grant.cap);
                write_params(&mut buf, &grant.params);
            }
            match &opt.degrade_note {
                Some(note) => {
                    buf.push(1);
                    write_str(&mut buf, note);
                }
                None => buf.push(0),
            }
        }

        write_len(&mut buf, self.active_specializations.len());
        for spec_id in &self.active_specializations {
            write_str(&mut buf, spec_id);
        }

        match &self.server_bundle_hash {
            Some(hash) => {
                buf.push(1);
                buf.extend_from_slice(hash);
            }
            None => buf.push(0),
        }

        buf.extend_from_slice(&self.agreed_at_seq.to_be_bytes());
        buf.extend_from_slice(&self.outcome_digest);
        buf
    }

    /// Compute the canonical BLAKE3 digest of this agreement.
    #[must_use]
    pub fn compute_hash(&self) -> [u8; 32] {
        let mut hasher = blake3::Hasher::new();
        hasher.update(&self.canonical_bytes());
        *hasher.finalize().as_bytes()
    }

    /// Verify schema version, structural invariants, canonical specialization
    /// ordering, and cryptographic BLAKE3 digest equality.
    pub fn verify_integrity(&self) -> Result<(), AgreementVerificationError> {
        if self.schema_version != SESSION_AGREEMENT_SCHEMA_VERSION {
            return Err(AgreementVerificationError::UnsupportedSchemaVersion {
                found: self.schema_version,
            });
        }
        if self.world_id.trim().is_empty() {
            return Err(AgreementVerificationError::EmptyField { field: "world_id" });
        }
        if self.release_digest.trim().is_empty() {
            return Err(AgreementVerificationError::EmptyField {
                field: "release_digest",
            });
        }
        if self.client_platform.trim().is_empty() {
            return Err(AgreementVerificationError::EmptyField {
                field: "client_platform",
            });
        }
        for (key, grant) in &self.granted {
            if key != &grant.cap {
                return Err(AgreementVerificationError::GrantKeyMismatch {
                    key: key.clone(),
                    grant_cap: grant.cap.clone(),
                });
            }
        }
        if self
            .active_specializations
            .windows(2)
            .any(|pair| pair[0] >= pair[1])
        {
            return Err(AgreementVerificationError::UncanonicalSpecializations);
        }
        let expected = self.compute_hash();
        if !ct_eq_32(&self.agreement_hash, &expected) {
            return Err(AgreementVerificationError::DigestMismatch {
                claimed: self.agreement_hash,
                expected,
            });
        }
        Ok(())
    }

    /// Verify both agreements are intact and confirm exact peer agreement match
    /// (used for `JoinOk` confirmation and `caps_inspect` drift detection).
    pub fn matches_peer(&self, peer: &Self) -> Result<(), AgreementVerificationError> {
        self.verify_integrity()?;
        peer.verify_integrity()?;
        if !ct_eq_32(&self.agreement_hash, &peer.agreement_hash) || self != peer {
            return Err(AgreementVerificationError::PeerMismatch {
                local: self.agreement_hash,
                peer: peer.agreement_hash,
            });
        }
        Ok(())
    }

    /// Lowercase 64-character hex encoding of [`Self::agreement_hash`].
    #[must_use]
    pub fn agreement_hash_hex(&self) -> String {
        to_hex(&self.agreement_hash)
    }

    /// Optional clauses that were NOT granted in this session.
    #[must_use]
    pub fn absent_optionals(&self) -> Vec<&OptionalResolution> {
        self.optional_status
            .iter()
            .filter(|opt| !opt.granted)
            .collect()
    }

    /// Optional clauses that WERE granted in this session.
    #[must_use]
    pub fn granted_optionals(&self) -> Vec<&OptionalResolution> {
        self.optional_status
            .iter()
            .filter(|opt| opt.granted)
            .collect()
    }

    /// Compute the `#5999` / `#12921` disclosure message set over all granted
    /// capabilities in this agreement.
    #[must_use]
    pub fn disclosure_message_set(&self, registry: &ProviderRegistry) -> BTreeSet<&'static str> {
        let granted_names: BTreeSet<String> = self.granted.keys().cloned().collect();
        let empty_opt = BTreeSet::new();
        message_set(registry, &granted_names, &empty_opt)
    }

    /// Evaluate this agreement against a stored `#12921` [`CapBaseline`].
    ///
    /// Fails closed (uncomputable diff carrying `unknown`) if the agreement
    /// itself fails [`Self::verify_integrity`].
    #[must_use]
    pub fn evaluate_against_baseline(
        &self,
        baseline: Option<&CapBaseline>,
        registry: &ProviderRegistry,
    ) -> ConnectVerdict {
        if self.verify_integrity().is_err() {
            return evaluate_connect(baseline, &self.release_digest, None);
        }
        let msg_set = self.disclosure_message_set(registry);
        evaluate_connect(baseline, &self.release_digest, Some(&msg_set))
    }
}

fn ct_eq_32(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

// ---------------------------------------------------------------------------
// IDEA-0583: Structured Shortfall Remediation & PreflightRefusal
// ---------------------------------------------------------------------------

/// Which party can resolve a pre-flight capability shortfall.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemediationActor {
    /// Client platform or shell implementation.
    ClientShell,
    /// Host/world server operator or local ceiling flags.
    HostOperator,
    /// End user's local capability denial/grant policy.
    UserPolicy,
    /// World or app manifest author.
    AppAuthor,
}

/// Machine-readable remediation category derived from a [`ShortfallReason`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemediationActionKind {
    /// Connect using a client platform or shell offering the missing capability.
    SwitchClientPlatform,
    /// Raise the host capability ceiling or pass an explicit local allowance flag.
    RequestHostCeilingAllowance,
    /// Review and lift the user's explicit denial for this capability.
    ReviewUserDenial,
    /// Narrow the requested parameter or widen the host/client parameter ceiling.
    NarrowParameterOrRaiseCeiling,
    /// Reconcile conflicting parameter requirements across `all_of` branches.
    ResolveConflictingRequirement,
    /// Fix an unknown capability, invalid parameter, or malformed expression bound.
    FixUnknownOrInvalidManifest,
}

/// Actionable remediation hint derived deterministically from a [`ShortfallNode`].
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShortfallRemediation {
    /// Capability name (empty for combinator/document-level bounds).
    pub cap: String,
    /// Specific parameter key, if applicable.
    pub param: Option<String>,
    /// Underlying machine-readable shortfall reason.
    pub reason: ShortfallReason,
    /// Actor able to remediate this shortfall.
    pub actor: RemediationActor,
    /// Machine-readable remediation action kind.
    pub action: RemediationActionKind,
    /// True when satisfying *any single* sibling alternative inside an `AnyOf`
    /// or `Prefer` resolves this branch; false for conjunctive (`AllOf`/root)
    /// requirements.
    pub alternative_branch: bool,
    /// Deterministic human-readable hint.
    pub hint: String,
}

/// Specialization failure preventing pre-flight from producing a session agreement.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnsupportedSpecializationRefusal {
    /// Specialization entry identifier.
    pub id: String,
    /// Declared divergence severity.
    pub divergence: DivergenceSeverity,
    /// Human-readable refusal reason.
    pub reason: String,
    /// Required capabilities missing on the evaluating client platform.
    pub missing_capabilities: BTreeSet<String>,
}

/// Structured refusal returned when pre-flight cannot establish a
/// [`SessionCapabilityAgreement`] (`IDEA-0583`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreflightRefusal {
    /// Target world identifier.
    pub world_id: String,
    /// Release digest evaluated.
    pub release_digest: String,
    /// Client platform identifier evaluated.
    pub client_platform: String,
    /// Structured capability shortfall tree, if the required expression failed.
    pub shortfall: Option<ShortfallNode>,
    /// Actionable remediation hints derived from `shortfall`.
    pub remediations: Vec<ShortfallRemediation>,
    /// Specialization failures (blocking `rules-divergent` interstitial or
    /// active specialization missing required capabilities).
    pub unsupported_specializations: Vec<UnsupportedSpecializationRefusal>,
    /// True when static scan was uncertified (fail-closed).
    pub scanned_uncertified: bool,
    /// Scanned capabilities absent from the declared requirements document.
    pub scanned_exceeds_declared: BTreeSet<String>,
    /// Scanned capabilities not present in the granted capability set.
    pub scanned_not_granted: BTreeSet<String>,
}

/// Extract blocking specialization refusals from a [`SpecializationPreflight`].
#[must_use]
pub fn specialization_refusals(
    preflight: &SpecializationPreflight,
) -> Vec<UnsupportedSpecializationRefusal> {
    let mut out = Vec::new();
    for active in &preflight.active_here {
        if active.divergence == DivergenceSeverity::RulesDivergent {
            out.push(UnsupportedSpecializationRefusal {
                id: active.id.clone(),
                divergence: active.divergence,
                reason: "specialization is rules-divergent and requires explicit interstitial acknowledgment".to_owned(),
                missing_capabilities: active.missing_capabilities.clone(),
            });
        } else if !active.missing_capabilities.is_empty() {
            out.push(UnsupportedSpecializationRefusal {
                id: active.id.clone(),
                divergence: active.divergence,
                reason: "active specialization requires capabilities not offered on this platform"
                    .to_owned(),
                missing_capabilities: active.missing_capabilities.clone(),
            });
        }
    }
    for other in &preflight.other_platforms {
        if other.divergence == DivergenceSeverity::RulesDivergent {
            out.push(UnsupportedSpecializationRefusal {
                id: other.id.clone(),
                divergence: other.divergence,
                reason: format!(
                    "world declares a rules-divergent specialization on `{}` requiring explicit interstitial acknowledgment",
                    other.platform
                ),
                missing_capabilities: BTreeSet::new(),
            });
        }
    }
    out
}

/// Exhaustively convert a [`ShortfallNode`] tree into deterministic actionable
/// [`ShortfallRemediation`] hints (`IDEA-0583`).
#[must_use]
pub fn remediate_shortfall(node: &ShortfallNode) -> Vec<ShortfallRemediation> {
    let mut out = Vec::new();
    collect_remediations(node, false, &mut out);
    out
}

fn collect_remediations(
    node: &ShortfallNode,
    alternative_branch: bool,
    out: &mut Vec<ShortfallRemediation>,
) {
    match node {
        ShortfallNode::Atom {
            cap,
            param,
            reason,
            detail,
        } => {
            let (actor, action, hint) = match reason {
                ShortfallReason::NotOfferedByClient => (
                    RemediationActor::ClientShell,
                    RemediationActionKind::SwitchClientPlatform,
                    format!("connect with a client platform/shell offering `{cap}` ({detail})"),
                ),
                ShortfallReason::NotOfferedByHost => (
                    RemediationActor::HostOperator,
                    RemediationActionKind::RequestHostCeilingAllowance,
                    format!(
                        "ask the host operator to allow `{cap}` in the world ceiling ({detail})"
                    ),
                ),
                ShortfallReason::DeniedByUser => (
                    RemediationActor::UserPolicy,
                    RemediationActionKind::ReviewUserDenial,
                    format!("review and lift your local denial of `{cap}` ({detail})"),
                ),
                ShortfallReason::ParamNarrowingViolation => {
                    let param_label = param.as_deref().unwrap_or("parameter");
                    let actor = if detail.contains("client offer") {
                        RemediationActor::ClientShell
                    } else {
                        RemediationActor::HostOperator
                    };
                    (
                        actor,
                        RemediationActionKind::NarrowParameterOrRaiseCeiling,
                        format!(
                            "narrow `{cap}.{param_label}` or raise the matching ceiling ({detail})"
                        ),
                    )
                }
                ShortfallReason::IncompatibleMerge => (
                    RemediationActor::AppAuthor,
                    RemediationActionKind::ResolveConflictingRequirement,
                    format!(
                        "reconcile conflicting `{cap}` requirements across `all_of` branches ({detail})"
                    ),
                ),
                ShortfallReason::UnknownCapability
                | ShortfallReason::UnknownParameter
                | ShortfallReason::InvalidParameterType
                | ShortfallReason::EmptyChoice
                | ShortfallReason::DepthLimitExceeded
                | ShortfallReason::NodeLimitExceeded => (
                    RemediationActor::AppAuthor,
                    RemediationActionKind::FixUnknownOrInvalidManifest,
                    format!("fix the capability requirements manifest: {detail}"),
                ),
            };
            let item = ShortfallRemediation {
                cap: cap.clone(),
                param: param.clone(),
                reason: *reason,
                actor,
                action,
                alternative_branch,
                hint,
            };
            if !out.contains(&item) {
                out.push(item);
            }
        }
        ShortfallNode::AllOfFailed { children } => {
            for child in children {
                collect_remediations(child, alternative_branch, out);
            }
        }
        ShortfallNode::AnyOfNoneMatched { attempted }
        | ShortfallNode::PreferNoneMatched { attempted } => {
            for child in attempted {
                collect_remediations(child, true, out);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// IDEA-0651: Structural Agreement Diffing & Silent-Narrowing Approval Policy
// ---------------------------------------------------------------------------

/// Direction of a single parameter change under the Track D §3.3 narrowing
/// partial order (`IDEA-0651`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParamChangeDirection {
    /// Identical effective parameter value.
    Unchanged,
    /// Strictly narrower (candidate `≺` baseline).
    Narrowed,
    /// Strictly wider (baseline `≺` candidate).
    Widened,
    /// Incomparable or unrecognized parameter change (fails closed to consent).
    Sideways,
}

/// Diff for a single capability parameter key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParamDiff {
    /// Parameter key name.
    pub key: String,
    /// Value in the baseline agreement (`None` when absent).
    pub before: Option<ParamVal>,
    /// Value in the candidate agreement (`None` when absent).
    pub after: Option<ParamVal>,
    /// Lattice direction of the change.
    pub direction: ParamChangeDirection,
}

/// Classification of how one capability grant changed between agreements.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GrantChangeKind {
    /// Grant is identical in baseline and candidate.
    Unchanged,
    /// Capability newly granted in candidate.
    Added,
    /// Capability dropped in candidate (strictly narrower).
    Removed,
    /// Capability retained with strictly narrower parameter constraints.
    Narrowed,
    /// Capability retained with strictly wider parameter constraints.
    Widened,
    /// Capability retained with mixed/incomparable/unrecognized parameter changes.
    Sideways,
}

/// Per-capability structural diff between baseline and candidate grants.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapGrantDiff {
    /// Capability name.
    pub cap: String,
    /// Overall change kind for this capability.
    pub kind: GrantChangeKind,
    /// Per-parameter diffs in canonical key order (only non-unchanged entries
    /// or all changed entries).
    pub param_diffs: Vec<ParamDiff>,
}

/// Classification of how an optional clause's resolution changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OptionalChangeKind {
    /// Clause status and grants are unchanged.
    Unchanged,
    /// New optional clause added and granted in candidate.
    AddedGranted,
    /// New optional clause added but not granted in candidate.
    AddedUngranted,
    /// Optional clause removed from candidate.
    Removed,
    /// Optional clause moved from ungranted to granted (widening).
    BecameGranted,
    /// Optional clause moved from granted to ungranted (narrowing/degradation).
    BecameDegraded,
    /// Clause remained granted, but its narrowed grants changed.
    GrantsChanged,
}

/// Diff for a single optional clause between two agreements.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OptionalClauseDiff {
    /// Optional clause identifier.
    pub id: String,
    /// Change classification.
    pub kind: OptionalChangeKind,
    /// Per-capability grant diffs within this optional clause.
    pub grant_diffs: Vec<CapGrantDiff>,
}

/// Structural change detected by comparing two [`CapRequirementsDoc`] ASTs
/// (`IDEA-0651`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DocStructureChange {
    /// Candidate introduces a required capability absent from baseline's
    /// required expression.
    NewRequiredCapability {
        /// Newly required capability name.
        cap: String,
    },
    /// Capabilities that were previously optional in baseline were promoted
    /// into candidate's required expression.
    OptionalPromotedToRequired {
        /// Identifier of the baseline optional clause.
        optional_id: String,
        /// Promoted capabilities.
        caps: BTreeSet<String>,
    },
    /// A `Prefer([...])` expression inverted the relative priority of two or
    /// more branches compared with the baseline document.
    PreferPriorityInversion {
        /// Branch preference order in the baseline document.
        before_order: Vec<String>,
        /// Branch preference order in the candidate document.
        after_order: Vec<String>,
    },
}

/// Full structural diff between a baseline and candidate
/// [`SessionCapabilityAgreement`] (`IDEA-0651`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgreementDiff {
    /// BLAKE3 digest of the baseline agreement.
    pub baseline_hash: [u8; 32],
    /// BLAKE3 digest of the candidate agreement.
    pub candidate_hash: [u8; 32],
    /// Per-capability grant diffs, canonically sorted by capability name.
    pub cap_diffs: Vec<CapGrantDiff>,
    /// Per-optional-clause diffs, canonically sorted by clause id.
    pub optional_diffs: Vec<OptionalClauseDiff>,
    /// Structural document-level changes when [`CapRequirementsDoc`]s were provided.
    pub doc_changes: Vec<DocStructureChange>,
    /// `#12921` disclosure-class diff when a [`ProviderRegistry`] was provided.
    pub disclosure_diff: Option<CapDiff>,
    /// Compound risk combinations newly introduced in candidate (e.g. combining
    /// `fs.scoped`/`fs.sandbox.*` with `http.fetch`, Track D §4.3 & §5.3).
    pub compound_escalation_added: Vec<String>,
}

impl AgreementDiff {
    /// True iff no capability grants, optional clauses, document structures,
    /// disclosure classes, or compound risks changed.
    #[must_use]
    pub fn is_equivalent(&self) -> bool {
        self.cap_diffs
            .iter()
            .all(|d| d.kind == GrantChangeKind::Unchanged)
            && self
                .optional_diffs
                .iter()
                .all(|d| d.kind == OptionalChangeKind::Unchanged)
            && self.doc_changes.is_empty()
            && self.disclosure_diff.as_ref().is_none_or(|d| !d.triggers())
            && self.compound_escalation_added.is_empty()
    }

    /// True iff any capability was added, widened, or changed sideways, any
    /// optional clause newly became granted or widened, any structural
    /// escalation occurred, or a compound risk combination was added.
    #[must_use]
    pub fn has_widening(&self) -> bool {
        let cap_widened = self.cap_diffs.iter().any(|d| {
            matches!(
                d.kind,
                GrantChangeKind::Added | GrantChangeKind::Widened | GrantChangeKind::Sideways
            )
        });
        let opt_widened = self.optional_diffs.iter().any(|d| {
            matches!(
                d.kind,
                OptionalChangeKind::AddedGranted | OptionalChangeKind::BecameGranted
            ) || (d.kind == OptionalChangeKind::GrantsChanged
                && d.grant_diffs.iter().any(|g| {
                    matches!(
                        g.kind,
                        GrantChangeKind::Added
                            | GrantChangeKind::Widened
                            | GrantChangeKind::Sideways
                    )
                }))
        });
        let disclosure_widened = self.disclosure_diff.as_ref().is_some_and(CapDiff::triggers);

        cap_widened
            || opt_widened
            || !self.doc_changes.is_empty()
            || disclosure_widened
            || !self.compound_escalation_added.is_empty()
    }

    /// True iff at least one capability was removed or narrowed, or an optional
    /// clause degraded or narrowed.
    #[must_use]
    pub fn has_narrowing(&self) -> bool {
        self.cap_diffs
            .iter()
            .any(|d| matches!(d.kind, GrantChangeKind::Removed | GrantChangeKind::Narrowed))
            || self.optional_diffs.iter().any(|d| {
                matches!(
                    d.kind,
                    OptionalChangeKind::Removed | OptionalChangeKind::BecameDegraded
                ) || (d.kind == OptionalChangeKind::GrantsChanged
                    && d.grant_diffs.iter().any(|g| {
                        matches!(g.kind, GrantChangeKind::Removed | GrantChangeKind::Narrowed)
                    }))
            })
    }

    /// True iff candidate is subsumed by baseline (`candidate ≼ baseline`) with
    /// zero widening, sideways changes, document escalations, or compound risks.
    #[must_use]
    pub fn is_strictly_narrower_or_equal(&self) -> bool {
        !self.has_widening()
    }

    /// Names of newly added capabilities.
    #[must_use]
    pub fn added_caps(&self) -> Vec<&str> {
        self.cap_diffs
            .iter()
            .filter(|d| d.kind == GrantChangeKind::Added)
            .map(|d| d.cap.as_str())
            .collect()
    }

    /// Names of removed capabilities.
    #[must_use]
    pub fn removed_caps(&self) -> Vec<&str> {
        self.cap_diffs
            .iter()
            .filter(|d| d.kind == GrantChangeKind::Removed)
            .map(|d| d.cap.as_str())
            .collect()
    }

    /// Names of capabilities whose parameters widened or moved sideways.
    #[must_use]
    pub fn widened_caps(&self) -> Vec<&str> {
        self.cap_diffs
            .iter()
            .filter(|d| matches!(d.kind, GrantChangeKind::Widened | GrantChangeKind::Sideways))
            .map(|d| d.cap.as_str())
            .collect()
    }

    /// Names of capabilities whose parameters strictly narrowed.
    #[must_use]
    pub fn narrowed_caps(&self) -> Vec<&str> {
        self.cap_diffs
            .iter()
            .filter(|d| d.kind == GrantChangeKind::Narrowed)
            .map(|d| d.cap.as_str())
            .collect()
    }
}

/// Policy controlling automatic approval versus explicit re-consent during
/// upgrades and reconnects (`IDEA-0651`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SilentNarrowingPolicy {
    /// Auto-approve when agreements are structurally equivalent.
    pub auto_approve_equivalent: bool,
    /// Auto-approve when candidate is strictly narrower than baseline
    /// (still requiring baseline re-baselining per `#5959 §5 path 4`).
    pub auto_approve_strict_narrowing: bool,
    /// Auto-approve when an optional clause degrades (`granted: true -> false`)
    /// or is removed.
    pub auto_approve_optional_degradation: bool,
    /// Force explicit consent when a `Prefer` fallback priority order inverts.
    pub require_consent_on_prefer_inversion: bool,
    /// Force explicit consent when a new required capability is added to the
    /// requirements document.
    pub require_consent_on_new_required_clause: bool,
    /// Force explicit consent when `#12921` disclosure classes expand.
    pub require_consent_on_new_disclosure_class: bool,
}

impl Default for SilentNarrowingPolicy {
    fn default() -> Self {
        Self {
            auto_approve_equivalent: true,
            auto_approve_strict_narrowing: true,
            auto_approve_optional_degradation: true,
            require_consent_on_prefer_inversion: true,
            require_consent_on_new_required_clause: true,
            require_consent_on_new_disclosure_class: true,
        }
    }
}

/// Specific reason explicit user consent is required by [`evaluate_approval_policy`].
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "trigger", rename_all = "snake_case")]
pub enum ConsentTrigger {
    /// Baseline or candidate agreement failed cryptographic integrity checks.
    IntegrityInvalid {
        /// Which side failed integrity verification (`"baseline"` or `"candidate"`).
        side: &'static str,
    },
    /// A new capability was added.
    CapabilityAdded {
        /// Added capability name.
        cap: String,
    },
    /// A capability parameter strictly widened.
    ParameterWidened {
        /// Capability name.
        cap: String,
        /// Parameter key.
        key: String,
    },
    /// A capability parameter changed sideways or was unrecognized (fail-closed).
    ParameterSideways {
        /// Capability name.
        cap: String,
        /// Parameter key.
        key: String,
    },
    /// An optional clause became granted or was newly added as granted.
    OptionalNewlyGranted {
        /// Optional clause identifier.
        id: String,
    },
    /// A new required capability appeared in the requirements document.
    NewRequiredClause {
        /// Newly required capability name.
        cap: String,
    },
    /// Previously optional capability was promoted to required.
    OptionalPromotedToRequired {
        /// Optional clause identifier.
        optional_id: String,
    },
    /// A `Prefer` combinator inverted branch priorities.
    PreferPriorityInversion,
    /// `#12921` disclosure classes expanded beyond the baseline.
    NewDisclosureClass {
        /// Newly disclosed class names.
        classes: Vec<String>,
    },
    /// Candidate newly combined high-risk capabilities (e.g. filesystem + HTTP).
    CompoundEscalationAdded {
        /// Compound risk identifier.
        risk: String,
    },
    /// Policy disabled silent auto-approval for equivalent agreements.
    EquivalentPolicyDisabled,
    /// Policy disabled silent auto-approval for strict narrowing.
    NarrowingPolicyDisabled,
    /// Policy disabled silent auto-approval for optional clause degradation.
    OptionalDegradationPolicyDisabled,
}

/// Decision produced by [`evaluate_approval_policy`] (`IDEA-0651`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApprovalDecision {
    /// Candidate is structurally equivalent to baseline; auto-approve silently.
    AutoApproveEquivalent {
        /// Computed diff (equivalent).
        diff: AgreementDiff,
    },
    /// Candidate is strictly narrower than baseline; auto-approve silently and
    /// re-baseline (`#5959 §5 path 4`) so a future re-widening prompts.
    AutoApproveSilentNarrowing {
        /// Computed diff detailing all narrowed capabilities and parameters.
        diff: AgreementDiff,
        /// Always `true` so callers narrow the persisted baseline.
        must_rebaseline: bool,
    },
    /// Candidate widens, changes sideways, or fails a policy/integrity gate;
    /// explicit user consent is mandatory.
    RequireExplicitConsent {
        /// Deterministic list of triggers requiring explicit consent.
        triggers: Vec<ConsentTrigger>,
        /// Full structural diff for UI/audit disclosure.
        diff: AgreementDiff,
    },
}

impl ApprovalDecision {
    /// True iff the candidate may proceed without prompting the user.
    #[must_use]
    pub const fn is_auto_approved(&self) -> bool {
        matches!(
            self,
            Self::AutoApproveEquivalent { .. } | Self::AutoApproveSilentNarrowing { .. }
        )
    }

    /// Borrow the underlying [`AgreementDiff`].
    #[must_use]
    pub const fn diff(&self) -> &AgreementDiff {
        match self {
            Self::AutoApproveEquivalent { diff }
            | Self::AutoApproveSilentNarrowing { diff, .. }
            | Self::RequireExplicitConsent { diff, .. } => diff,
        }
    }
}

/// Compute the structural diff between two [`SessionCapabilityAgreement`]s.
#[must_use]
pub fn diff_agreements(
    baseline: &SessionCapabilityAgreement,
    candidate: &SessionCapabilityAgreement,
    registry: Option<&ProviderRegistry>,
) -> AgreementDiff {
    diff_agreements_with_docs(baseline, candidate, None, None, registry)
}

/// Compute structural changes between two [`CapRequirementsDoc`] ASTs:
/// new required capabilities, optional-to-required promotions, and `Prefer`
/// fallback-priority inversions.
#[must_use]
pub fn diff_requirements_docs(
    baseline_doc: &CapRequirementsDoc,
    candidate_doc: &CapRequirementsDoc,
) -> Vec<DocStructureChange> {
    let mut changes = Vec::new();
    let base_req = collect_referenced_caps(&baseline_doc.required);
    let cand_req = collect_referenced_caps(&candidate_doc.required);

    let mut promoted_caps = BTreeSet::new();
    for opt in &baseline_doc.optional {
        let opt_caps = collect_referenced_caps(&opt.expr);
        let promoted: BTreeSet<String> = opt_caps
            .into_iter()
            .filter(|c| !base_req.contains(c) && cand_req.contains(c))
            .collect();
        if !promoted.is_empty() {
            promoted_caps.extend(promoted.iter().cloned());
            changes.push(DocStructureChange::OptionalPromotedToRequired {
                optional_id: opt.id.clone(),
                caps: promoted,
            });
        }
    }

    for cap in cand_req.difference(&base_req) {
        if !promoted_caps.contains(cap) {
            changes.push(DocStructureChange::NewRequiredCapability { cap: cap.clone() });
        }
    }

    let mut base_prefers = Vec::new();
    collect_prefer_orders(&baseline_doc.required, &mut base_prefers);
    let mut cand_prefers = Vec::new();
    collect_prefer_orders(&candidate_doc.required, &mut cand_prefers);

    for b_order in &base_prefers {
        for c_order in &cand_prefers {
            if has_priority_inversion(b_order, c_order) {
                let change = DocStructureChange::PreferPriorityInversion {
                    before_order: b_order.clone(),
                    after_order: c_order.clone(),
                };
                if !changes.contains(&change) {
                    changes.push(change);
                }
            }
        }
    }

    changes.sort();
    changes.dedup();
    changes
}

/// Compute the structural diff between two [`SessionCapabilityAgreement`]s,
/// optionally enriched with [`CapRequirementsDoc`] AST diffs and `#12921`
/// disclosure-class diffs.
#[must_use]
pub fn diff_agreements_with_docs(
    baseline: &SessionCapabilityAgreement,
    candidate: &SessionCapabilityAgreement,
    baseline_doc: Option<&CapRequirementsDoc>,
    candidate_doc: Option<&CapRequirementsDoc>,
    registry: Option<&ProviderRegistry>,
) -> AgreementDiff {
    let cap_diffs = diff_grant_maps(&baseline.granted, &candidate.granted);
    let optional_diffs =
        diff_optional_statuses(&baseline.optional_status, &candidate.optional_status);

    let doc_changes = match (baseline_doc, candidate_doc) {
        (Some(b), Some(c)) => diff_requirements_docs(b, c),
        _ => Vec::new(),
    };

    let disclosure_diff = registry.map(|reg| {
        let base_msgs = baseline.disclosure_message_set(reg);
        let cand_msgs = candidate.disclosure_message_set(reg);
        compare(&base_msgs, &cand_msgs)
    });

    let compound_escalation_added =
        detect_compound_escalations(&baseline.granted, &candidate.granted);

    AgreementDiff {
        baseline_hash: baseline.agreement_hash,
        candidate_hash: candidate.agreement_hash,
        cap_diffs,
        optional_diffs,
        doc_changes,
        disclosure_diff,
        compound_escalation_added,
    }
}

/// Evaluate whether transitioning from `baseline` to `candidate` may
/// auto-approve silently or requires explicit user consent (`IDEA-0651`).
///
/// Fails closed if either agreement fails [`SessionCapabilityAgreement::verify_integrity`].
#[must_use]
pub fn evaluate_approval_policy(
    baseline: &SessionCapabilityAgreement,
    candidate: &SessionCapabilityAgreement,
    baseline_doc: Option<&CapRequirementsDoc>,
    candidate_doc: Option<&CapRequirementsDoc>,
    registry: Option<&ProviderRegistry>,
    policy: &SilentNarrowingPolicy,
) -> ApprovalDecision {
    let diff =
        diff_agreements_with_docs(baseline, candidate, baseline_doc, candidate_doc, registry);
    let mut triggers = Vec::new();

    if baseline.verify_integrity().is_err() {
        triggers.push(ConsentTrigger::IntegrityInvalid { side: "baseline" });
    }
    if candidate.verify_integrity().is_err() {
        triggers.push(ConsentTrigger::IntegrityInvalid { side: "candidate" });
    }

    for cap_diff in &diff.cap_diffs {
        match cap_diff.kind {
            GrantChangeKind::Added => {
                triggers.push(ConsentTrigger::CapabilityAdded {
                    cap: cap_diff.cap.clone(),
                });
            }
            GrantChangeKind::Widened | GrantChangeKind::Sideways => {
                for p in &cap_diff.param_diffs {
                    match p.direction {
                        ParamChangeDirection::Widened => {
                            triggers.push(ConsentTrigger::ParameterWidened {
                                cap: cap_diff.cap.clone(),
                                key: p.key.clone(),
                            });
                        }
                        ParamChangeDirection::Sideways => {
                            triggers.push(ConsentTrigger::ParameterSideways {
                                cap: cap_diff.cap.clone(),
                                key: p.key.clone(),
                            });
                        }
                        ParamChangeDirection::Unchanged | ParamChangeDirection::Narrowed => {}
                    }
                }
            }
            GrantChangeKind::Unchanged | GrantChangeKind::Removed | GrantChangeKind::Narrowed => {}
        }
    }

    for opt_diff in &diff.optional_diffs {
        match opt_diff.kind {
            OptionalChangeKind::AddedGranted | OptionalChangeKind::BecameGranted => {
                triggers.push(ConsentTrigger::OptionalNewlyGranted {
                    id: opt_diff.id.clone(),
                });
            }
            OptionalChangeKind::BecameDegraded | OptionalChangeKind::Removed => {
                if !policy.auto_approve_optional_degradation {
                    triggers.push(ConsentTrigger::OptionalDegradationPolicyDisabled);
                }
            }
            OptionalChangeKind::GrantsChanged => {
                for g in &opt_diff.grant_diffs {
                    if matches!(
                        g.kind,
                        GrantChangeKind::Added
                            | GrantChangeKind::Widened
                            | GrantChangeKind::Sideways
                    ) {
                        triggers.push(ConsentTrigger::OptionalNewlyGranted {
                            id: opt_diff.id.clone(),
                        });
                        break;
                    }
                }
            }
            OptionalChangeKind::Unchanged | OptionalChangeKind::AddedUngranted => {}
        }
    }

    for doc_change in &diff.doc_changes {
        match doc_change {
            DocStructureChange::NewRequiredCapability { cap } => {
                if policy.require_consent_on_new_required_clause {
                    triggers.push(ConsentTrigger::NewRequiredClause { cap: cap.clone() });
                }
            }
            DocStructureChange::OptionalPromotedToRequired { optional_id, .. } => {
                triggers.push(ConsentTrigger::OptionalPromotedToRequired {
                    optional_id: optional_id.clone(),
                });
            }
            DocStructureChange::PreferPriorityInversion { .. } => {
                if policy.require_consent_on_prefer_inversion {
                    triggers.push(ConsentTrigger::PreferPriorityInversion);
                }
            }
        }
    }

    if policy.require_consent_on_new_disclosure_class
        && let Some(ref d) = diff.disclosure_diff
        && d.triggers()
    {
        triggers.push(ConsentTrigger::NewDisclosureClass {
            classes: d.new_classes.clone(),
        });
    }

    for risk in &diff.compound_escalation_added {
        triggers.push(ConsentTrigger::CompoundEscalationAdded { risk: risk.clone() });
    }

    triggers.sort();
    triggers.dedup();

    if !triggers.is_empty() {
        return ApprovalDecision::RequireExplicitConsent { triggers, diff };
    }

    if diff.is_equivalent() {
        if policy.auto_approve_equivalent {
            ApprovalDecision::AutoApproveEquivalent { diff }
        } else {
            ApprovalDecision::RequireExplicitConsent {
                triggers: vec![ConsentTrigger::EquivalentPolicyDisabled],
                diff,
            }
        }
    } else if policy.auto_approve_strict_narrowing {
        ApprovalDecision::AutoApproveSilentNarrowing {
            diff,
            must_rebaseline: true,
        }
    } else {
        ApprovalDecision::RequireExplicitConsent {
            triggers: vec![ConsentTrigger::NarrowingPolicyDisabled],
            diff,
        }
    }
}

// ---------------------------------------------------------------------------
// Internal parameter subsumption lattice & structural helpers
// ---------------------------------------------------------------------------

fn diff_grant_maps(
    baseline: &BTreeMap<String, NarrowedCapGrant>,
    candidate: &BTreeMap<String, NarrowedCapGrant>,
) -> Vec<CapGrantDiff> {
    let mut all_caps: BTreeSet<&str> = BTreeSet::new();
    for k in baseline.keys() {
        all_caps.insert(k.as_str());
    }
    for k in candidate.keys() {
        all_caps.insert(k.as_str());
    }

    let mut diffs = Vec::new();
    for cap in all_caps {
        match (baseline.get(cap), candidate.get(cap)) {
            (None, Some(after)) => {
                let param_diffs = after
                    .params
                    .iter()
                    .map(|(k, v)| ParamDiff {
                        key: k.clone(),
                        before: None,
                        after: Some(v.clone()),
                        direction: ParamChangeDirection::Widened,
                    })
                    .collect();
                diffs.push(CapGrantDiff {
                    cap: cap.to_owned(),
                    kind: GrantChangeKind::Added,
                    param_diffs,
                });
            }
            (Some(before), None) => {
                let param_diffs = before
                    .params
                    .iter()
                    .map(|(k, v)| ParamDiff {
                        key: k.clone(),
                        before: Some(v.clone()),
                        after: None,
                        direction: ParamChangeDirection::Narrowed,
                    })
                    .collect();
                diffs.push(CapGrantDiff {
                    cap: cap.to_owned(),
                    kind: GrantChangeKind::Removed,
                    param_diffs,
                });
            }
            (Some(before), Some(after)) => {
                diffs.push(diff_single_grant(cap, &before.params, &after.params));
            }
            (None, None) => {}
        }
    }
    diffs
}

fn diff_single_grant(
    cap: &str,
    before_params: &BTreeMap<String, ParamVal>,
    after_params: &BTreeMap<String, ParamVal>,
) -> CapGrantDiff {
    let mut keys: BTreeSet<&str> = BTreeSet::new();
    for k in before_params.keys() {
        keys.insert(k.as_str());
    }
    for k in after_params.keys() {
        keys.insert(k.as_str());
    }

    let mut param_diffs = Vec::new();
    let mut any_narrowed = false;
    let mut any_widened = false;
    let mut any_sideways = false;

    for key in keys {
        let before = before_params.get(key);
        let after = after_params.get(key);
        let direction = compare_param(cap, key, before, after);
        match direction {
            ParamChangeDirection::Unchanged => {}
            ParamChangeDirection::Narrowed => {
                any_narrowed = true;
                param_diffs.push(ParamDiff {
                    key: key.to_owned(),
                    before: before.cloned(),
                    after: after.cloned(),
                    direction,
                });
            }
            ParamChangeDirection::Widened => {
                any_widened = true;
                param_diffs.push(ParamDiff {
                    key: key.to_owned(),
                    before: before.cloned(),
                    after: after.cloned(),
                    direction,
                });
            }
            ParamChangeDirection::Sideways => {
                any_sideways = true;
                param_diffs.push(ParamDiff {
                    key: key.to_owned(),
                    before: before.cloned(),
                    after: after.cloned(),
                    direction,
                });
            }
        }
    }

    let kind = if any_sideways || (any_narrowed && any_widened) {
        GrantChangeKind::Sideways
    } else if any_widened {
        GrantChangeKind::Widened
    } else if any_narrowed {
        GrantChangeKind::Narrowed
    } else {
        GrantChangeKind::Unchanged
    };

    CapGrantDiff {
        cap: cap.to_owned(),
        kind,
        param_diffs,
    }
}

fn diff_optional_statuses(
    baseline: &[OptionalResolution],
    candidate: &[OptionalResolution],
) -> Vec<OptionalClauseDiff> {
    let base_map: BTreeMap<&str, &OptionalResolution> =
        baseline.iter().map(|o| (o.id.as_str(), o)).collect();
    let cand_map: BTreeMap<&str, &OptionalResolution> =
        candidate.iter().map(|o| (o.id.as_str(), o)).collect();

    let mut all_ids: BTreeSet<&str> = BTreeSet::new();
    all_ids.extend(base_map.keys().copied());
    all_ids.extend(cand_map.keys().copied());

    let mut out = Vec::new();
    for id in all_ids {
        match (base_map.get(id), cand_map.get(id)) {
            (None, Some(after)) => {
                let kind = if after.granted {
                    OptionalChangeKind::AddedGranted
                } else {
                    OptionalChangeKind::AddedUngranted
                };
                out.push(OptionalClauseDiff {
                    id: id.to_owned(),
                    kind,
                    grant_diffs: diff_grant_maps(&BTreeMap::new(), &after.grants),
                });
            }
            (Some(before), None) => {
                out.push(OptionalClauseDiff {
                    id: id.to_owned(),
                    kind: OptionalChangeKind::Removed,
                    grant_diffs: diff_grant_maps(&before.grants, &BTreeMap::new()),
                });
            }
            (Some(before), Some(after)) => {
                let grant_diffs = diff_grant_maps(&before.grants, &after.grants);
                let kind = match (before.granted, after.granted) {
                    (false, false) => OptionalChangeKind::Unchanged,
                    (false, true) => OptionalChangeKind::BecameGranted,
                    (true, false) => OptionalChangeKind::BecameDegraded,
                    (true, true) => {
                        if grant_diffs
                            .iter()
                            .all(|g| g.kind == GrantChangeKind::Unchanged)
                        {
                            OptionalChangeKind::Unchanged
                        } else {
                            OptionalChangeKind::GrantsChanged
                        }
                    }
                };
                out.push(OptionalClauseDiff {
                    id: id.to_owned(),
                    kind,
                    grant_diffs,
                });
            }
            (None, None) => {}
        }
    }
    out
}

/// Compare a single capability parameter under the Track D §3.3 narrowing lattice.
///
/// Unknown capabilities, unknown keys, or invalid/mismatched value types ALWAYS
/// fail closed as [`ParamChangeDirection::Sideways`].
#[must_use]
pub fn compare_param(
    cap: &str,
    key: &str,
    before: Option<&ParamVal>,
    after: Option<&ParamVal>,
) -> ParamChangeDirection {
    if before == after {
        return ParamChangeDirection::Unchanged;
    }
    match (cap, key) {
        ("http.fetch", "allow") => compare_http_allow(before, after),
        ("http.fetch", "methods") => compare_http_methods(before, after),
        ("http.fetch", "max_bytes" | "max_redirects")
        | ("fs.sandbox.read" | "fs.sandbox.write" | "fs.scoped", "max_bytes" | "max_files")
        | (
            "kv.get" | "kv.set" | "kv.delete" | "blob.get" | "blob.put" | "blob.delete",
            "max_bytes" | "max_keys" | "max_item_bytes",
        ) => compare_upper_bound_int(before, after, 0),
        ("http.fetch", "timeout_ms") | ("time.tick", "max_timers") => {
            compare_upper_bound_int(before, after, 1)
        }
        ("time.tick", "min_interval_ms") => compare_lower_bound_int(before, after, 1),
        ("fs.sandbox.read" | "fs.sandbox.write" | "fs.scoped", "scope") => {
            compare_fs_scope(before, after)
        }
        ("fs.sandbox.read", "mode") => compare_fs_mode(before, after, 0),
        ("fs.sandbox.write" | "fs.scoped", "mode") => compare_fs_mode(before, after, 1),
        _ => ParamChangeDirection::Sideways,
    }
}

fn compare_http_allow(before: Option<&ParamVal>, after: Option<&ParamVal>) -> ParamChangeDirection {
    let Ok(b_set) = parse_canonical_hosts(before) else {
        return ParamChangeDirection::Sideways;
    };
    let Ok(a_set) = parse_canonical_hosts(after) else {
        return ParamChangeDirection::Sideways;
    };
    match (b_set, a_set) {
        (None, None) => ParamChangeDirection::Unchanged,
        (None, Some(_)) => ParamChangeDirection::Narrowed,
        (Some(_), None) => ParamChangeDirection::Widened,
        (Some(b), Some(a)) => compare_sets(&b, &a),
    }
}

fn parse_canonical_hosts(val: Option<&ParamVal>) -> Result<Option<BTreeSet<String>>, ()> {
    let Some(v) = val else {
        return Ok(None);
    };
    let ParamVal::StrList(entries) = v else {
        return Err(());
    };
    let mut set = BTreeSet::new();
    for entry in entries {
        let Ok(canonical) = validate_http_fetch_entry(entry) else {
            return Err(());
        };
        set.insert(canonical);
    }
    Ok(Some(set))
}

fn compare_http_methods(
    before: Option<&ParamVal>,
    after: Option<&ParamVal>,
) -> ParamChangeDirection {
    let Ok(b) = parse_methods(before) else {
        return ParamChangeDirection::Sideways;
    };
    let Ok(a) = parse_methods(after) else {
        return ParamChangeDirection::Sideways;
    };
    compare_sets(&b, &a)
}

fn parse_methods(val: Option<&ParamVal>) -> Result<BTreeSet<String>, ()> {
    let Some(v) = val else {
        return Ok(["GET".to_owned(), "HEAD".to_owned()].into_iter().collect());
    };
    let ParamVal::StrList(entries) = v else {
        return Err(());
    };
    let mut set = BTreeSet::new();
    for raw in entries {
        let upper = raw.to_ascii_uppercase();
        if !matches!(
            upper.as_str(),
            "GET" | "HEAD" | "POST" | "PUT" | "DELETE" | "PATCH" | "OPTIONS"
        ) {
            return Err(());
        }
        set.insert(upper);
    }
    Ok(set)
}

fn compare_sets(before: &BTreeSet<String>, after: &BTreeSet<String>) -> ParamChangeDirection {
    if before == after {
        ParamChangeDirection::Unchanged
    } else if after.is_subset(before) {
        ParamChangeDirection::Narrowed
    } else if before.is_subset(after) {
        ParamChangeDirection::Widened
    } else {
        ParamChangeDirection::Sideways
    }
}

fn compare_upper_bound_int(
    before: Option<&ParamVal>,
    after: Option<&ParamVal>,
    min_valid: i64,
) -> ParamChangeDirection {
    let Ok(b) = parse_int_opt(before, min_valid) else {
        return ParamChangeDirection::Sideways;
    };
    let Ok(a) = parse_int_opt(after, min_valid) else {
        return ParamChangeDirection::Sideways;
    };
    match (b, a) {
        (None, None) => ParamChangeDirection::Unchanged,
        (None, Some(_)) => ParamChangeDirection::Narrowed,
        (Some(_), None) => ParamChangeDirection::Widened,
        (Some(bv), Some(av)) => match av.cmp(&bv) {
            std::cmp::Ordering::Equal => ParamChangeDirection::Unchanged,
            std::cmp::Ordering::Less => ParamChangeDirection::Narrowed,
            std::cmp::Ordering::Greater => ParamChangeDirection::Widened,
        },
    }
}

/// Lower-bound integer comparison (e.g. `time.tick.min_interval_ms`):
/// LARGER value = slower = NARROWED; SMALLER value = faster = WIDENED!
fn compare_lower_bound_int(
    before: Option<&ParamVal>,
    after: Option<&ParamVal>,
    min_valid: i64,
) -> ParamChangeDirection {
    let Ok(b) = parse_int_opt(before, min_valid) else {
        return ParamChangeDirection::Sideways;
    };
    let Ok(a) = parse_int_opt(after, min_valid) else {
        return ParamChangeDirection::Sideways;
    };
    match (b, a) {
        (None, None) => ParamChangeDirection::Unchanged,
        (None, Some(_)) => ParamChangeDirection::Narrowed,
        (Some(_), None) => ParamChangeDirection::Widened,
        (Some(bv), Some(av)) => match av.cmp(&bv) {
            std::cmp::Ordering::Equal => ParamChangeDirection::Unchanged,
            std::cmp::Ordering::Greater => ParamChangeDirection::Narrowed,
            std::cmp::Ordering::Less => ParamChangeDirection::Widened,
        },
    }
}

const fn parse_int_opt(val: Option<&ParamVal>, min_valid: i64) -> Result<Option<i64>, ()> {
    match val {
        None => Ok(None),
        Some(ParamVal::Int(v)) if *v >= min_valid => Ok(Some(*v)),
        _ => Err(()),
    }
}

fn compare_fs_scope(before: Option<&ParamVal>, after: Option<&ParamVal>) -> ParamChangeDirection {
    let Ok(b) = parse_fs_scope_rank(before) else {
        return ParamChangeDirection::Sideways;
    };
    let Ok(a) = parse_fs_scope_rank(after) else {
        return ParamChangeDirection::Sideways;
    };
    match a.cmp(&b) {
        std::cmp::Ordering::Equal => ParamChangeDirection::Unchanged,
        std::cmp::Ordering::Less => ParamChangeDirection::Narrowed,
        std::cmp::Ordering::Greater => ParamChangeDirection::Widened,
    }
}

fn parse_fs_scope_rank(val: Option<&ParamVal>) -> Result<u8, ()> {
    match val {
        None => Ok(0),
        Some(ParamVal::Str(s)) => match s.as_str() {
            "per-world-user" => Ok(0),
            "per-world" => Ok(1),
            "per-user" => Ok(2),
            _ => Err(()),
        },
        _ => Err(()),
    }
}

fn compare_fs_mode(
    before: Option<&ParamVal>,
    after: Option<&ParamVal>,
    default_rank: u8,
) -> ParamChangeDirection {
    let Ok(b) = parse_fs_mode_rank(before, default_rank) else {
        return ParamChangeDirection::Sideways;
    };
    let Ok(a) = parse_fs_mode_rank(after, default_rank) else {
        return ParamChangeDirection::Sideways;
    };
    match a.cmp(&b) {
        std::cmp::Ordering::Equal => ParamChangeDirection::Unchanged,
        std::cmp::Ordering::Less => ParamChangeDirection::Narrowed,
        std::cmp::Ordering::Greater => ParamChangeDirection::Widened,
    }
}

fn parse_fs_mode_rank(val: Option<&ParamVal>, default_rank: u8) -> Result<u8, ()> {
    match val {
        None => Ok(default_rank),
        Some(ParamVal::Str(s)) => match s.as_str() {
            "ro" => Ok(0),
            "rw" => Ok(1),
            _ => Err(()),
        },
        _ => Err(()),
    }
}

fn detect_compound_escalations(
    baseline: &BTreeMap<String, NarrowedCapGrant>,
    candidate: &BTreeMap<String, NarrowedCapGrant>,
) -> Vec<String> {
    let has_fs = |m: &BTreeMap<String, NarrowedCapGrant>| {
        m.contains_key("fs.scoped")
            || m.contains_key("fs.sandbox.read")
            || m.contains_key("fs.sandbox.write")
    };
    let has_net = |m: &BTreeMap<String, NarrowedCapGrant>| m.contains_key("http.fetch");

    let mut out = Vec::new();
    if !(has_fs(baseline) && has_net(baseline)) && (has_fs(candidate) && has_net(candidate)) {
        out.push("fs_plus_http_fetch".to_owned());
    }
    out
}

fn collect_prefer_orders(expr: &CapExpr, out: &mut Vec<Vec<String>>) {
    match expr {
        CapExpr::Atom { .. } => {}
        CapExpr::AllOf(children) | CapExpr::AnyOf(children) => {
            for child in children {
                collect_prefer_orders(child, out);
            }
        }
        CapExpr::Prefer(branches) => {
            let labels: Vec<String> = branches
                .iter()
                .map(|b| {
                    let caps: Vec<String> = collect_referenced_caps(b).into_iter().collect();
                    caps.join("+")
                })
                .collect();
            if labels.len() >= 2 {
                out.push(labels);
            }
            for child in branches {
                collect_prefer_orders(child, out);
            }
        }
    }
}

fn has_priority_inversion(before: &[String], after: &[String]) -> bool {
    let before_pos: BTreeMap<&str, usize> = before
        .iter()
        .enumerate()
        .map(|(idx, label)| (label.as_str(), idx))
        .collect();
    let shared_in_after: Vec<usize> = after
        .iter()
        .filter_map(|label| before_pos.get(label.as_str()).copied())
        .collect();
    shared_in_after.windows(2).any(|pair| pair[0] > pair[1])
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::cap_baseline::CapBaseline;
    use crate::cap_expr::{CapOfferSet, EvalContext, OptionalClause, evaluate_requirements};
    use crate::world_caps::PROVIDER_REGISTRY;

    fn make_agreement(
        doc: &CapRequirementsDoc,
        host: &CapOfferSet,
        client: &CapOfferSet,
        seq: u64,
    ) -> SessionCapabilityAgreement {
        let denied = BTreeSet::new();
        let ctx = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: host,
            client_offers: client,
            user_denied: &denied,
            release_digest: "sha256:rel-v1",
        };
        let outcome = evaluate_requirements(doc, &ctx);
        SessionCapabilityAgreement::from_outcome(
            "world-alpha",
            "sha256:rel-v1",
            "terminal-http-scoped",
            &outcome,
            vec![
                "spec-b".to_owned(),
                "spec-a".to_owned(),
                "spec-a".to_owned(),
            ],
            Some([7u8; 32]),
            seq,
        )
        .unwrap()
    }

    #[test]
    fn agreement_blake3_digest_symmetry_integrity_and_inspection() {
        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(vec![
                CapExpr::atom("Screen"),
                CapExpr::atom_with_params(
                    "http.fetch",
                    BTreeMap::from([(
                        "allow".to_owned(),
                        ParamVal::StrList(vec!["api.example.com".to_owned()]),
                    )]),
                ),
            ]),
            optional: vec![OptionalClause {
                id: "live-tick".to_owned(),
                expr: CapExpr::atom("time.tick"),
                degrade_note: Some("Manual refresh only.".to_owned()),
            }],
        };
        let offers = CapOfferSet::from_names(["Screen", "http.fetch"]).with_param(
            "http.fetch",
            "allow",
            ParamVal::StrList(vec!["api.example.com".to_owned()]),
        );

        let client_agr = make_agreement(&doc, &offers, &offers, 42);
        let server_agr = make_agreement(&doc, &offers, &offers, 42);

        assert_eq!(client_agr.active_specializations, vec!["spec-a", "spec-b"]);
        assert_eq!(client_agr.agreement_hash, server_agr.agreement_hash);
        assert_eq!(client_agr.agreement_hash_hex().len(), 64);
        assert!(client_agr.verify_integrity().is_ok());
        assert!(client_agr.matches_peer(&server_agr).is_ok());
        assert_eq!(client_agr.absent_optionals().len(), 1);
        assert_eq!(client_agr.granted_optionals().len(), 0);

        // Tampering any field breaks verify_integrity().
        let mut tampered = server_agr;
        tampered.agreed_at_seq = 43;
        assert!(matches!(
            tampered.verify_integrity(),
            Err(AgreementVerificationError::DigestMismatch { .. })
        ));
        assert!(matches!(
            client_agr.matches_peer(&tampered),
            Err(AgreementVerificationError::DigestMismatch { .. })
        ));

        // Peer with different valid sequence fails PeerMismatch.
        let other_seq = make_agreement(&doc, &offers, &offers, 99);
        assert!(matches!(
            client_agr.matches_peer(&other_seq),
            Err(AgreementVerificationError::PeerMismatch { .. })
        ));

        // Live inspection rejects ungranted capability invocation.
        let ok_inspect = SessionCapInspection {
            agreement: client_agr.clone(),
            invocation_counts: BTreeMap::from([("http.fetch".to_owned(), 3)]),
        };
        assert!(ok_inspect.verify().is_ok());

        let bad_inspect = SessionCapInspection {
            agreement: client_agr.clone(),
            invocation_counts: BTreeMap::from([("exec.python".to_owned(), 1)]),
        };
        assert!(matches!(
            bad_inspect.verify(),
            Err(InspectionError::UngrantedCapabilityInvoked { cap }) if cap == "exec.python"
        ));

        // #12921 CapBaseline bridge.
        let verdict_first = client_agr.evaluate_against_baseline(None, &PROVIDER_REGISTRY);
        assert!(matches!(verdict_first, ConnectVerdict::FirstConnect { .. }));
        let msgs: BTreeSet<String> = client_agr
            .disclosure_message_set(&PROVIDER_REGISTRY)
            .into_iter()
            .map(str::to_owned)
            .collect();
        let baseline = CapBaseline::establish(
            "world-alpha",
            "sha256:rel-v1",
            msgs,
            crate::cap_class::CAP_CLASS_TABLE_VERSION,
            crate::cap_baseline::BaselineHistoryKind::Accept,
            "2026-12-08T00:00:00Z",
        );
        assert_eq!(
            client_agr.evaluate_against_baseline(Some(&baseline), &PROVIDER_REGISTRY),
            ConnectVerdict::SameReleaseAndTable
        );
    }

    #[test]
    fn shortfall_remediation_covers_all_reasons_and_alternatives() {
        let tree = ShortfallNode::AnyOfNoneMatched {
            attempted: vec![
                ShortfallNode::Atom {
                    cap: "http.fetch".to_owned(),
                    param: Some("allow".to_owned()),
                    reason: ShortfallReason::ParamNarrowingViolation,
                    detail: "host ceiling forbids evil.test".to_owned(),
                },
                ShortfallNode::AllOfFailed {
                    children: vec![
                        ShortfallNode::Atom {
                            cap: "chat.say".to_owned(),
                            param: None,
                            reason: ShortfallReason::NotOfferedByHost,
                            detail: "host ceiling excludes chat.say".to_owned(),
                        },
                        ShortfallNode::Atom {
                            cap: "clipboard.read".to_owned(),
                            param: None,
                            reason: ShortfallReason::DeniedByUser,
                            detail: "user denied clipboard.read".to_owned(),
                        },
                    ],
                },
            ],
        };
        let hints = remediate_shortfall(&tree);
        assert_eq!(hints.len(), 3);
        assert!(hints.iter().all(|h| h.alternative_branch));
        assert_eq!(hints[0].actor, RemediationActor::HostOperator);
        assert_eq!(
            hints[0].action,
            RemediationActionKind::NarrowParameterOrRaiseCeiling
        );
        assert_eq!(hints[1].actor, RemediationActor::HostOperator);
        assert_eq!(hints[2].actor, RemediationActor::UserPolicy);
    }

    #[test]
    fn approval_policy_auto_approves_narrowing_and_blocks_widening_and_tick_speedup() {
        let base_doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(vec![
                CapExpr::atom_with_params(
                    "http.fetch",
                    BTreeMap::from([
                        (
                            "allow".to_owned(),
                            ParamVal::StrList(vec![
                                "a.example.com".to_owned(),
                                "b.example.com".to_owned(),
                            ]),
                        ),
                        ("max_bytes".to_owned(), ParamVal::Int(1024)),
                    ]),
                ),
                CapExpr::atom_with_params(
                    "time.tick",
                    BTreeMap::from([("min_interval_ms".to_owned(), ParamVal::Int(100))]),
                ),
            ]),
            optional: vec![],
        };
        let narrow_doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(vec![
                CapExpr::atom_with_params(
                    "http.fetch",
                    BTreeMap::from([
                        (
                            "allow".to_owned(),
                            ParamVal::StrList(vec!["a.example.com".to_owned()]),
                        ),
                        ("max_bytes".to_owned(), ParamVal::Int(512)),
                    ]),
                ),
                CapExpr::atom_with_params(
                    "time.tick",
                    BTreeMap::from([("min_interval_ms".to_owned(), ParamVal::Int(250))]),
                ),
            ]),
            optional: vec![],
        };
        let faster_tick_doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(vec![
                CapExpr::atom_with_params(
                    "http.fetch",
                    BTreeMap::from([
                        (
                            "allow".to_owned(),
                            ParamVal::StrList(vec!["a.example.com".to_owned()]),
                        ),
                        ("max_bytes".to_owned(), ParamVal::Int(512)),
                    ]),
                ),
                CapExpr::atom_with_params(
                    "time.tick",
                    BTreeMap::from([("min_interval_ms".to_owned(), ParamVal::Int(50))]),
                ),
            ]),
            optional: vec![],
        };

        let offers = CapOfferSet::from_names(["http.fetch", "time.tick"])
            .with_param(
                "http.fetch",
                "allow",
                ParamVal::StrList(vec!["a.example.com".to_owned(), "b.example.com".to_owned()]),
            )
            .with_param("http.fetch", "max_bytes", ParamVal::Int(2048))
            .with_param("time.tick", "min_interval_ms", ParamVal::Int(10));

        let base = make_agreement(&base_doc, &offers, &offers, 1);
        let narrow = make_agreement(&narrow_doc, &offers, &offers, 2);
        let faster = make_agreement(&faster_tick_doc, &offers, &offers, 3);
        let policy = SilentNarrowingPolicy::default();

        // Reflexivity: equivalent auto-approves.
        let eq_dec = evaluate_approval_policy(
            &base,
            &base,
            Some(&base_doc),
            Some(&base_doc),
            Some(&PROVIDER_REGISTRY),
            &policy,
        );
        assert!(matches!(
            eq_dec,
            ApprovalDecision::AutoApproveEquivalent { .. }
        ));

        // Strict narrowing auto-approves with must_rebaseline = true.
        let nar_dec = evaluate_approval_policy(
            &base,
            &narrow,
            Some(&base_doc),
            Some(&narrow_doc),
            Some(&PROVIDER_REGISTRY),
            &policy,
        );
        assert!(matches!(
            nar_dec,
            ApprovalDecision::AutoApproveSilentNarrowing {
                must_rebaseline: true,
                ..
            }
        ));

        // Antisymmetry: reversing narrow -> base forces explicit consent!
        let rev_dec = evaluate_approval_policy(
            &narrow,
            &base,
            Some(&narrow_doc),
            Some(&base_doc),
            Some(&PROVIDER_REGISTRY),
            &policy,
        );
        assert!(matches!(
            rev_dec,
            ApprovalDecision::RequireExplicitConsent { .. }
        ));

        // Speeding up time.tick.min_interval_ms (100 -> 50) is WIDENING -> consent required!
        let fast_dec = evaluate_approval_policy(
            &base,
            &faster,
            Some(&base_doc),
            Some(&faster_tick_doc),
            Some(&PROVIDER_REGISTRY),
            &policy,
        );
        match fast_dec {
            ApprovalDecision::RequireExplicitConsent { triggers, .. } => {
                assert!(triggers.contains(&ConsentTrigger::ParameterWidened {
                    cap: "time.tick".to_owned(),
                    key: "min_interval_ms".to_owned(),
                }));
            }
            other => panic!("expected explicit consent for faster tick, got {other:?}"),
        }

        // Tampered agreement fails closed with IntegrityInvalid!
        let mut bad_candidate = narrow;
        bad_candidate.agreed_at_seq = 999;
        let bad_dec = evaluate_approval_policy(
            &base,
            &bad_candidate,
            None,
            None,
            Some(&PROVIDER_REGISTRY),
            &policy,
        );
        assert!(matches!(
            bad_dec,
            ApprovalDecision::RequireExplicitConsent { ref triggers, .. }
                if triggers.contains(&ConsentTrigger::IntegrityInvalid { side: "candidate" })
        ));
    }

    #[test]
    fn doc_diff_detects_optional_promotion_and_prefer_priority_inversion() {
        let base_doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::Prefer(vec![CapExpr::atom("kv.get"), CapExpr::atom("blob.get")]),
            optional: vec![OptionalClause {
                id: "opt-chat".to_owned(),
                expr: CapExpr::atom("chat.say"),
                degrade_note: None,
            }],
        };
        let cand_doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(vec![
                CapExpr::Prefer(vec![CapExpr::atom("blob.get"), CapExpr::atom("kv.get")]),
                CapExpr::atom("chat.say"),
            ]),
            optional: vec![],
        };
        let changes = diff_requirements_docs(&base_doc, &cand_doc);
        assert!(changes.iter().any(|c| matches!(
            c,
            DocStructureChange::OptionalPromotedToRequired { optional_id, caps }
                if optional_id == "opt-chat" && caps.contains("chat.say")
        )));
        assert!(
            changes
                .iter()
                .any(|c| matches!(c, DocStructureChange::PreferPriorityInversion { .. }))
        );
    }

    #[test]
    fn agreement_tampering_every_field_including_server_bundle_hash_fails_closed() {
        // Kills surviving mutant M2a (omitting server_bundle_hash from canonical_bytes)
        // and verifies single-bit / structural tampering of every hashed field fails
        // both verify_integrity() and matches_peer().
        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom("Screen"),
            optional: vec![],
        };
        let offers = CapOfferSet::from_names(["Screen"]);
        let baseline = make_agreement(&doc, &offers, &offers, 7);
        assert!(baseline.server_bundle_hash.is_some());
        assert!(baseline.verify_integrity().is_ok());
        assert!(baseline.matches_peer(&baseline).is_ok());

        // 1. server_bundle_hash 1-bit flip
        let mut flip_bundle = baseline.clone();
        flip_bundle.server_bundle_hash.as_mut().unwrap()[0] ^= 0x01;
        assert!(matches!(
            flip_bundle.verify_integrity(),
            Err(AgreementVerificationError::DigestMismatch { .. })
        ));
        assert!(matches!(
            baseline.matches_peer(&flip_bundle),
            Err(AgreementVerificationError::DigestMismatch { .. })
        ));

        // 2. server_bundle_hash Some(_) -> None
        let mut drop_bundle = baseline.clone();
        drop_bundle.server_bundle_hash = None;
        assert!(matches!(
            drop_bundle.verify_integrity(),
            Err(AgreementVerificationError::DigestMismatch { .. })
        ));
        assert!(matches!(
            baseline.matches_peer(&drop_bundle),
            Err(AgreementVerificationError::DigestMismatch { .. })
        ));

        // Also verify re-hashed agreement with different server_bundle_hash produces a distinct digest!
        let mut rehashed_no_bundle = drop_bundle;
        rehashed_no_bundle.agreement_hash = rehashed_no_bundle.compute_hash();
        assert_ne!(rehashed_no_bundle.agreement_hash, baseline.agreement_hash);
        assert!(matches!(
            baseline.matches_peer(&rehashed_no_bundle),
            Err(AgreementVerificationError::PeerMismatch { .. })
        ));

        // 3. world_id
        let mut bad_world = baseline.clone();
        bad_world.world_id = "world-beta".to_owned();
        assert!(matches!(
            bad_world.verify_integrity(),
            Err(AgreementVerificationError::DigestMismatch { .. })
        ));
        assert!(baseline.matches_peer(&bad_world).is_err());

        // 4. release_digest
        let mut bad_rel = baseline.clone();
        bad_rel.release_digest = "sha256:rel-v2".to_owned();
        assert!(matches!(
            bad_rel.verify_integrity(),
            Err(AgreementVerificationError::DigestMismatch { .. })
        ));
        assert!(baseline.matches_peer(&bad_rel).is_err());

        // 5. client_platform
        let mut bad_plat = baseline.clone();
        bad_plat.client_platform = "roc-web-wasm".to_owned();
        assert!(matches!(
            bad_plat.verify_integrity(),
            Err(AgreementVerificationError::DigestMismatch { .. })
        ));
        assert!(baseline.matches_peer(&bad_plat).is_err());

        // 6. active_specializations (mutation & uncanonical order)
        let mut bad_spec = baseline.clone();
        bad_spec.active_specializations[0] = "spec-x".to_owned();
        assert!(bad_spec.verify_integrity().is_err());
        assert!(baseline.matches_peer(&bad_spec).is_err());

        let mut unsorted_spec = baseline.clone();
        unsorted_spec.active_specializations.reverse();
        assert!(matches!(
            unsorted_spec.verify_integrity(),
            Err(AgreementVerificationError::UncanonicalSpecializations)
        ));
        assert!(baseline.matches_peer(&unsorted_spec).is_err());

        // 7. outcome_digest
        let mut bad_outcome = baseline.clone();
        bad_outcome.outcome_digest[31] ^= 0x80;
        assert!(matches!(
            bad_outcome.verify_integrity(),
            Err(AgreementVerificationError::DigestMismatch { .. })
        ));
        assert!(baseline.matches_peer(&bad_outcome).is_err());

        // 8. agreement_hash
        let mut bad_hash = baseline.clone();
        bad_hash.agreement_hash[15] ^= 0x04;
        assert!(matches!(
            bad_hash.verify_integrity(),
            Err(AgreementVerificationError::DigestMismatch { .. })
        ));
        assert!(baseline.matches_peer(&bad_hash).is_err());
    }

    #[test]
    fn unknown_params_invalid_types_and_mixed_narrow_widen_fail_closed_as_sideways() {
        // Kills surviving mutant M3b (unknown param keys classified as Narrowed
        // instead of Sideways in compare_param).
        assert_eq!(
            compare_param(
                "http.fetch",
                "unknown_param_key",
                Some(&ParamVal::Int(100)),
                Some(&ParamVal::Int(50)),
            ),
            ParamChangeDirection::Sideways
        );
        assert_eq!(
            compare_param(
                "unknown.future.cap",
                "max_bytes",
                Some(&ParamVal::Int(100)),
                Some(&ParamVal::Int(50)),
            ),
            ParamChangeDirection::Sideways
        );
        assert_eq!(
            compare_param(
                "http.fetch",
                "max_bytes",
                Some(&ParamVal::Str("1024".to_owned())),
                Some(&ParamVal::Int(512)),
            ),
            ParamChangeDirection::Sideways
        );
        assert_eq!(
            compare_param(
                "http.fetch",
                "allow",
                Some(&ParamVal::StrList(vec!["api.example.com".to_owned()])),
                Some(&ParamVal::StrList(vec![
                    "https://api.example.com".to_owned()
                ])),
            ),
            ParamChangeDirection::Sideways
        );
        assert_eq!(
            compare_param(
                "time.tick",
                "min_interval_ms",
                Some(&ParamVal::Bool(true)),
                Some(&ParamVal::Int(200)),
            ),
            ParamChangeDirection::Sideways
        );

        // End-to-end evaluate_approval_policy with an unknown parameter key on a
        // valid, integrity-checked SessionCapabilityAgreement MUST require explicit
        // consent with ConsentTrigger::ParameterSideways!
        let base_doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom_with_params(
                "http.fetch",
                BTreeMap::from([(
                    "allow".to_owned(),
                    ParamVal::StrList(vec!["a.example.com".to_owned(), "b.example.com".to_owned()]),
                )]),
            ),
            optional: vec![],
        };
        let offers = CapOfferSet::from_names(["http.fetch"])
            .with_param(
                "http.fetch",
                "allow",
                ParamVal::StrList(vec!["a.example.com".to_owned(), "b.example.com".to_owned()]),
            )
            .with_param(
                "http.fetch",
                "methods",
                ParamVal::StrList(vec!["GET".to_owned(), "HEAD".to_owned(), "POST".to_owned()]),
            );

        let mut base = make_agreement(&base_doc, &offers, &offers, 10);
        base.granted
            .get_mut("http.fetch")
            .unwrap()
            .params
            .insert("unknown_flag".to_owned(), ParamVal::Int(10));
        base.agreement_hash = base.compute_hash();

        let mut cand_unknown = base.clone();
        cand_unknown.agreed_at_seq = 11;
        cand_unknown
            .granted
            .get_mut("http.fetch")
            .unwrap()
            .params
            .insert("unknown_flag".to_owned(), ParamVal::Int(5));
        cand_unknown.agreement_hash = cand_unknown.compute_hash();

        let policy = SilentNarrowingPolicy::default();
        let dec = evaluate_approval_policy(
            &base,
            &cand_unknown,
            None,
            None,
            Some(&PROVIDER_REGISTRY),
            &policy,
        );
        match dec {
            ApprovalDecision::RequireExplicitConsent { triggers, .. } => {
                assert!(
                    triggers.contains(&ConsentTrigger::ParameterSideways {
                        cap: "http.fetch".to_owned(),
                        key: "unknown_flag".to_owned(),
                    }),
                    "expected ParameterSideways trigger, got {triggers:?}"
                );
            }
            other => panic!("expected RequireExplicitConsent on unknown param, got {other:?}"),
        }

        // Mixed narrowing + widening: narrow `http.fetch.allow` (drop b.example.com)
        // while widening `http.fetch.methods` (add POST) -> Sideways + explicit consent!
        let mixed_base_doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom_with_params(
                "http.fetch",
                BTreeMap::from([
                    (
                        "allow".to_owned(),
                        ParamVal::StrList(vec![
                            "a.example.com".to_owned(),
                            "b.example.com".to_owned(),
                        ]),
                    ),
                    (
                        "methods".to_owned(),
                        ParamVal::StrList(vec!["GET".to_owned()]),
                    ),
                ]),
            ),
            optional: vec![],
        };
        let mixed_cand_doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom_with_params(
                "http.fetch",
                BTreeMap::from([
                    (
                        "allow".to_owned(),
                        ParamVal::StrList(vec!["a.example.com".to_owned()]),
                    ),
                    (
                        "methods".to_owned(),
                        ParamVal::StrList(vec!["GET".to_owned(), "POST".to_owned()]),
                    ),
                ]),
            ),
            optional: vec![],
        };
        let mixed_base = make_agreement(&mixed_base_doc, &offers, &offers, 20);
        let mixed_cand = make_agreement(&mixed_cand_doc, &offers, &offers, 21);
        let mixed_diff = diff_agreements(&mixed_base, &mixed_cand, Some(&PROVIDER_REGISTRY));
        assert!(
            mixed_diff
                .cap_diffs
                .iter()
                .any(|g| g.cap == "http.fetch" && g.kind == GrantChangeKind::Sideways)
        );
        let mixed_dec = evaluate_approval_policy(
            &mixed_base,
            &mixed_cand,
            Some(&mixed_base_doc),
            Some(&mixed_cand_doc),
            Some(&PROVIDER_REGISTRY),
            &policy,
        );
        match mixed_dec {
            ApprovalDecision::RequireExplicitConsent { triggers, .. } => {
                assert!(triggers.contains(&ConsentTrigger::ParameterWidened {
                    cap: "http.fetch".to_owned(),
                    key: "methods".to_owned(),
                }));
            }
            other => {
                panic!("expected RequireExplicitConsent for mixed narrow+widen, got {other:?}")
            }
        }
    }
}
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod serde_tests {
    use super::*;

    fn sample_agreement() -> SessionCapabilityAgreement {
        SessionCapabilityAgreement {
            schema_version: SESSION_AGREEMENT_SCHEMA_VERSION,
            world_id: "world-alpha".to_owned(),
            release_digest: "deadbeef".to_owned(),
            client_platform: "linux-x86_64".to_owned(),
            granted: BTreeMap::new(),
            optional_status: Vec::new(),
            active_specializations: Vec::new(),
            server_bundle_hash: Some([9u8; 32]),
            agreed_at_seq: 1,
            outcome_digest: [1u8; 32],
            agreement_hash: [2u8; 32],
        }
    }

    #[test]
    fn session_capability_agreement_rejects_unknown_fields() {
        let agreement = sample_agreement();
        let mut value = serde_json::to_value(&agreement).unwrap();
        let round_tripped: SessionCapabilityAgreement =
            serde_json::from_value(value.clone()).unwrap();
        assert_eq!(round_tripped, agreement);

        value
            .as_object_mut()
            .unwrap()
            .insert("unexpected_grant".to_owned(), serde_json::json!(true));
        let err = serde_json::from_value::<SessionCapabilityAgreement>(value).unwrap_err();
        assert!(err.to_string().contains("unknown field"));
    }

    #[test]
    fn session_cap_inspection_rejects_unknown_fields() {
        let inspection = SessionCapInspection {
            agreement: sample_agreement(),
            invocation_counts: BTreeMap::new(),
        };
        let mut value = serde_json::to_value(&inspection).unwrap();
        let round_tripped: SessionCapInspection =
            serde_json::from_value(value.clone()).unwrap();
        assert_eq!(round_tripped, inspection);

        value
            .as_object_mut()
            .unwrap()
            .insert("unexpected".to_owned(), serde_json::json!(1));
        let err = serde_json::from_value::<SessionCapInspection>(value).unwrap_err();
        assert!(err.to_string().contains("unknown field"));
    }

    #[test]
    fn preflight_refusal_rejects_unknown_fields() {
        let refusal = PreflightRefusal {
            world_id: "world-alpha".to_owned(),
            release_digest: "deadbeef".to_owned(),
            client_platform: "linux-x86_64".to_owned(),
            shortfall: None,
            remediations: Vec::new(),
            unsupported_specializations: Vec::new(),
            scanned_uncertified: false,
            scanned_exceeds_declared: BTreeSet::new(),
            scanned_not_granted: BTreeSet::new(),
        };
        let mut value = serde_json::to_value(&refusal).unwrap();
        let round_tripped: PreflightRefusal = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(round_tripped, refusal);

        value
            .as_object_mut()
            .unwrap()
            .insert("override_allow".to_owned(), serde_json::json!(true));
        let err = serde_json::from_value::<PreflightRefusal>(value).unwrap_err();
        assert!(err.to_string().contains("unknown field"));
    }

    #[test]
    fn silent_narrowing_policy_rejects_unknown_fields() {
        let policy = SilentNarrowingPolicy {
            auto_approve_equivalent: true,
            auto_approve_strict_narrowing: true,
            auto_approve_optional_degradation: true,
            require_consent_on_prefer_inversion: true,
            require_consent_on_new_required_clause: true,
            require_consent_on_new_disclosure_class: true,
        };
        let mut value = serde_json::to_value(policy).unwrap();
        let round_tripped: SilentNarrowingPolicy =
            serde_json::from_value(value.clone()).unwrap();
        assert_eq!(round_tripped, policy);

        value
            .as_object_mut()
            .unwrap()
            .insert("auto_approve_widening".to_owned(), serde_json::json!(true));
        let err = serde_json::from_value::<SilentNarrowingPolicy>(value).unwrap_err();
        assert!(err.to_string().contains("unknown field"));
    }
}
