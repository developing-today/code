//! Per-domain distributed leasing policy, hard local-first non-expiring
//! ownership invariant, and capability/session bridges (`IDEA-0542`, Track A §4.6).
//!
//! ## Hard Local-First Non-Expiring Ownership Invariant
//!
//! Local user ownership ([`OwnershipScope::LocalOwner`]) and private local
//! petnames ([`OwnershipScope::LocalPetname`]) **NEVER expire**. Every
//! scope-taking API in this module checks [`OwnershipScope::require_lease_domain`]
//! as its very first operation and fails closed with
//! [`LeasePolicyError::LocalOwnershipCannotExpire`] regardless of requested TTL
//! (`0`, `1`, `u64::MAX`), policy table state, or token validity.
//!
//! ## Zero Ambient Clocks
//!
//! This module contains zero calls to `SystemTime::now()` or `Instant::now()`.
//! All deadline and renewal checks consume caller-supplied `now_mono_ms: u64`.

mod bridges;

use std::fmt;

use id_core::jini_lease::{
    LeaseDomain, LeaseError, LeaseFence, LeaseRenewalDelegate, LeaseToken, LocalLeaseWindow,
    MAX_LEASE_TTL_MS, MAX_RENEWAL_DELEGATION_DEPTH,
};
use serde::{Deserialize, Serialize};

use crate::agent_delegation::DelegationRefusal;
use crate::cap_agreement::{AgreementVerificationError, InspectionError};

pub use bridges::{
    AGENT_DELEGATION_LEASE_SCOPE_DOMAIN, LeasedSessionAgreement,
    SESSION_AGREEMENT_LEASE_SCOPE_DOMAIN, VerifiedLeasedAgentJoin, agent_delegation_scope_digest,
    session_agreement_scope_digest, verify_leased_agent_delegation,
    verify_leased_agent_renewal_delegate, verify_leased_session_agreement,
    verify_leased_session_inspection,
};

/// Hard ceiling on any configured domain policy TTL (365 days in milliseconds).
pub const MAX_POLICY_TTL_MS: u64 = MAX_LEASE_TTL_MS;

/// Hard ceiling on a domain's configured `LeaseMap` batch size.
pub const MAX_POLICY_BATCH_SIZE: usize = 1_024;

/// Hard ceiling on a domain's configured renewal delegation depth.
pub const MAX_POLICY_RENEWAL_DELEGATION_DEPTH: u8 = MAX_RENEWAL_DELEGATION_DEPTH;

/// Ownership and authority scope distinguishing permanently non-expiring
/// local-first ownership from lease-eligible distributed authority domains.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OwnershipScope {
    /// Durable local user ownership (local Ed25519 keys, local signed graph,
    /// local saved worlds, pinned local bookmarks). NEVER expires.
    LocalOwner,
    /// Private local petname table (`id-core/src/petname.rs`). NEVER expires offline.
    LocalPetname,
    /// Active cross-peer or guest-app capability grant or agent delegation.
    DelegatedCapability,
    /// Time-bounded economic/authority escrow hold or debit allowance.
    GrantHold,
    /// Active world/shell session presence, input lock, or `SessionPool` slot.
    WorldSession,
    /// Epoch-fenced mutable write lease (e.g., `#2819` / `#7572` spill).
    WriteEpoch,
    /// Remote/upstream global namespace registration or discovery pointer.
    NamespaceRegistration,
}

impl OwnershipScope {
    /// All seven ownership scopes in declaration order.
    pub const ALL: [Self; 7] = [
        Self::LocalOwner,
        Self::LocalPetname,
        Self::DelegatedCapability,
        Self::GrantHold,
        Self::WorldSession,
        Self::WriteEpoch,
        Self::NamespaceRegistration,
    ];

    /// Returns `true` iff this scope represents permanently non-expiring local ownership.
    pub const fn is_local_non_expiring(self) -> bool {
        matches!(self, Self::LocalOwner | Self::LocalPetname)
    }

    /// Returns `true` iff this scope may be governed by a distributed lease.
    pub const fn is_lease_eligible(self) -> bool {
        !self.is_local_non_expiring()
    }

    /// Map this scope to its wire [`LeaseDomain`], or `None` for non-expiring local scopes.
    pub const fn lease_domain(self) -> Option<LeaseDomain> {
        match self {
            Self::LocalOwner | Self::LocalPetname => None,
            Self::DelegatedCapability => Some(LeaseDomain::Capability),
            Self::GrantHold => Some(LeaseDomain::GrantHold),
            Self::WorldSession => Some(LeaseDomain::WorldSession),
            Self::WriteEpoch => Some(LeaseDomain::WriteEpoch),
            Self::NamespaceRegistration => Some(LeaseDomain::NamespaceReg),
        }
    }

    /// Require a lease-eligible domain, failing closed FIRST for local ownership scopes.
    pub const fn require_lease_domain(self) -> Result<LeaseDomain, LeasePolicyError> {
        match self.lease_domain() {
            Some(domain) => Ok(domain),
            None => Err(LeasePolicyError::LocalOwnershipCannotExpire { scope: self }),
        }
    }

    /// Total bijection from wire [`LeaseDomain`] onto the 5 lease-eligible scopes.
    pub const fn from_lease_domain(domain: LeaseDomain) -> Self {
        match domain {
            LeaseDomain::Capability => Self::DelegatedCapability,
            LeaseDomain::GrantHold => Self::GrantHold,
            LeaseDomain::WorldSession => Self::WorldSession,
            LeaseDomain::WriteEpoch => Self::WriteEpoch,
            LeaseDomain::NamespaceReg => Self::NamespaceRegistration,
        }
    }

    /// Stable canonical `snake_case` string name for this scope.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LocalOwner => "local_owner",
            Self::LocalPetname => "local_petname",
            Self::DelegatedCapability => "delegated_capability",
            Self::GrantHold => "grant_hold",
            Self::WorldSession => "world_session",
            Self::WriteEpoch => "write_epoch",
            Self::NamespaceRegistration => "namespace_registration",
        }
    }
}

impl fmt::Display for OwnershipScope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Specific invariant violated by a [`DomainLeasePolicy`] configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PolicyViolation {
    /// `min_ttl_ms` was zero.
    ZeroMinTtl,
    /// `max_ttl_ms` exceeded [`MAX_POLICY_TTL_MS`].
    MaxTtlExceedsCeiling {
        /// Configured maximum TTL.
        max_ttl_ms: u64,
        /// Hard policy ceiling.
        ceiling_ms: u64,
    },
    /// `default_ttl_ms` was smaller than `min_ttl_ms`.
    DefaultBelowMin {
        /// Configured minimum TTL.
        min_ttl_ms: u64,
        /// Configured default TTL.
        default_ttl_ms: u64,
    },
    /// `default_ttl_ms` exceeded `max_ttl_ms`.
    DefaultExceedsMax {
        /// Configured default TTL.
        default_ttl_ms: u64,
        /// Configured maximum TTL.
        max_ttl_ms: u64,
    },
    /// `min_renewal_margin_ms` was zero.
    ZeroRenewalMargin,
    /// `min_renewal_margin_ms` was greater than or equal to `max_ttl_ms`.
    RenewalMarginExceedsMax {
        /// Configured minimum renewal margin.
        min_renewal_margin_ms: u64,
        /// Configured maximum TTL.
        max_ttl_ms: u64,
    },
    /// `min_renewal_margin_ms` was greater than or equal to `min_ttl_ms`.
    RenewalMarginExceedsMin {
        /// Configured minimum renewal margin.
        min_renewal_margin_ms: u64,
        /// Configured minimum TTL.
        min_ttl_ms: u64,
    },
    /// `max_renewal_delegation_depth` exceeded [`MAX_POLICY_RENEWAL_DELEGATION_DEPTH`].
    DelegationDepthExceedsCeiling {
        /// Configured delegation depth.
        depth: u8,
        /// Hard policy ceiling.
        ceiling: u8,
    },
    /// `max_batch_size` was zero.
    ZeroBatchSize,
    /// `max_batch_size` exceeded [`MAX_POLICY_BATCH_SIZE`].
    BatchSizeExceedsCeiling {
        /// Configured maximum batch size.
        max_batch_size: usize,
        /// Hard policy ceiling.
        ceiling: usize,
    },
}

impl fmt::Display for PolicyViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroMinTtl => f.write_str("min_ttl_ms must be > 0"),
            Self::MaxTtlExceedsCeiling {
                max_ttl_ms,
                ceiling_ms,
            } => write!(
                f,
                "max_ttl_ms ({max_ttl_ms}) exceeds ceiling ({ceiling_ms})"
            ),
            Self::DefaultBelowMin {
                min_ttl_ms,
                default_ttl_ms,
            } => write!(
                f,
                "default_ttl_ms ({default_ttl_ms}) is below min_ttl_ms ({min_ttl_ms})"
            ),
            Self::DefaultExceedsMax {
                default_ttl_ms,
                max_ttl_ms,
            } => write!(
                f,
                "default_ttl_ms ({default_ttl_ms}) exceeds max_ttl_ms ({max_ttl_ms})"
            ),
            Self::ZeroRenewalMargin => f.write_str("min_renewal_margin_ms must be > 0"),
            Self::RenewalMarginExceedsMax {
                min_renewal_margin_ms,
                max_ttl_ms,
            } => write!(
                f,
                "min_renewal_margin_ms ({min_renewal_margin_ms}) must be < max_ttl_ms ({max_ttl_ms})"
            ),
            Self::RenewalMarginExceedsMin {
                min_renewal_margin_ms,
                min_ttl_ms,
            } => write!(
                f,
                "min_renewal_margin_ms ({min_renewal_margin_ms}) must be < min_ttl_ms ({min_ttl_ms})"
            ),
            Self::DelegationDepthExceedsCeiling { depth, ceiling } => write!(
                f,
                "max_renewal_delegation_depth ({depth}) exceeds ceiling ({ceiling})"
            ),
            Self::ZeroBatchSize => f.write_str("max_batch_size must be > 0"),
            Self::BatchSizeExceedsCeiling {
                max_batch_size,
                ceiling,
            } => write!(
                f,
                "max_batch_size ({max_batch_size}) exceeds ceiling ({ceiling})"
            ),
        }
    }
}

impl std::error::Error for PolicyViolation {}

/// Typed fail-closed errors returned by [`LeasePolicyTable`] and lease bridges.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LeasePolicyError {
    /// Attempted to negotiate, renew, or attach an expiring lease to local ownership.
    LocalOwnershipCannotExpire {
        /// Local ownership scope that was rejected.
        scope: OwnershipScope,
    },
    /// A [`DomainLeasePolicy`] violated an internal configuration invariant.
    InvalidPolicy {
        /// Offending lease domain.
        domain: LeaseDomain,
        /// Specific policy invariant violated.
        violation: PolicyViolation,
    },
    /// A [`LeaseToken`]'s domain did not match the requested [`OwnershipScope`].
    DomainScopeMismatch {
        /// Target ownership scope.
        scope: OwnershipScope,
        /// Domain required by `scope`.
        expected: LeaseDomain,
        /// Domain carried by the token.
        actual: LeaseDomain,
    },
    /// Requested TTL was explicitly `Some(0)`.
    ZeroRequestedTtl,
    /// Requested TTL was strictly below `policy.min_ttl_ms` (never clamped up).
    RequestedTtlBelowMin {
        /// Target lease domain.
        domain: LeaseDomain,
        /// Caller's requested TTL in ms.
        requested_ttl_ms: u64,
        /// Domain minimum TTL in ms.
        min_ttl_ms: u64,
    },
    /// Batch size was `0` or exceeded `policy.max_batch_size`.
    BatchSizeOutOfBounds {
        /// Target lease domain.
        domain: LeaseDomain,
        /// Submitted batch size.
        batch_len: usize,
        /// Maximum permitted batch size.
        max_batch_size: usize,
    },
    /// Token's `granted_ttl_ms` fell below the domain policy minimum.
    TtlBelowPolicyMin {
        /// Target lease domain.
        domain: LeaseDomain,
        /// Token's granted TTL.
        granted_ttl_ms: u64,
        /// Policy minimum TTL.
        min_ttl_ms: u64,
    },
    /// Token's `granted_ttl_ms` exceeded the domain policy maximum.
    TtlExceedsPolicyMax {
        /// Target lease domain.
        domain: LeaseDomain,
        /// Token's granted TTL.
        granted_ttl_ms: u64,
        /// Policy maximum TTL.
        max_ttl_ms: u64,
    },
    /// Renewable token's `max_renew_ttl_ms` fell outside `[min_ttl_ms, max_ttl_ms]`.
    InvalidRenewCeiling {
        /// Target lease domain.
        domain: LeaseDomain,
        /// Token's `max_renew_ttl_ms`.
        max_renew_ttl_ms: u64,
        /// Policy minimum TTL.
        min_ttl_ms: u64,
        /// Policy maximum TTL.
        max_ttl_ms: u64,
    },
    /// Non-renewable token carried non-zero `max_renew_ttl_ms` or `renewer_delegate_pk`.
    NonRenewableCarriesRenewalFields {
        /// Offending lease identifier bytes.
        lease_id: [u8; 16],
    },
    /// Attempted to renew or delegate a non-renewable lease token.
    LeaseNotRenewable {
        /// Target lease identifier bytes.
        lease_id: [u8; 16],
    },
    /// Domain policy sets `max_renewal_delegation_depth == 0`, forbidding delegation.
    RenewalDelegationForbidden {
        /// Domain forbidding renewal delegation.
        domain: LeaseDomain,
    },
    /// Delegation depth was `0` or exceeded `policy.max_renewal_delegation_depth`.
    RenewalDelegationDepthExceeded {
        /// Target lease domain.
        domain: LeaseDomain,
        /// Presented delegation depth.
        depth: u8,
        /// Policy ceiling.
        max_depth: u8,
    },
    /// Delegate key was not authorized by the lease token or bridge rules.
    DelegateNotAuthorized,
    /// Delegate binding (`lease_id`, `domain`, `grantor_pk`, `holder_pk`, or chain link) mismatched.
    DelegateBindingMismatch,
    /// Delegate attempted to widen `max_renew_ttl_ms` beyond token or policy ceiling.
    DelegateTtlWidening {
        /// Delegate's claimed `max_renew_ttl_ms`.
        delegate_max_ttl_ms: u64,
        /// Effective ceiling allowed by token and policy.
        effective_ceiling_ms: u64,
    },
    /// Renewal delegate's outer [`LocalLeaseWindow`] expired.
    DelegateExpired {
        /// Delegate window deadline.
        deadline_mono_ms: u64,
        /// Current local monotonic timestamp.
        now_mono_ms: u64,
    },
    /// Token issuer key did not match pinned `expected_grantor`.
    GrantorMismatch,
    /// Token holder key did not match pinned `expected_holder`.
    HolderMismatch,
    /// Token `scope_digest` did not match pinned `expected_scope_digest`.
    ScopeDigestMismatch,
    /// Lease has been explicitly cancelled or revoked.
    LeaseRevoked {
        /// Revoked lease identifier bytes.
        lease_id: [u8; 16],
    },
    /// Token epoch was older than the active [`LeaseFence`] epoch.
    StaleLeaseEpoch {
        /// Presented token epoch.
        presented: u64,
        /// Current active fence epoch.
        active: u64,
    },
    /// Local monotonic window was invalid or claimed a span exceeding `token.granted_ttl_ms()`.
    WindowTokenMismatch,
    /// Caller's `now_mono_ms` preceded the window anchor timestamp.
    ClockBeforeWindowAnchor {
        /// Local window anchor timestamp.
        anchor_mono_ms: u64,
        /// Caller-supplied monotonic clock.
        now_mono_ms: u64,
    },
    /// Lease window reached or passed its deadline.
    LeaseExpired {
        /// Expired lease identifier bytes.
        lease_id: [u8; 16],
        /// Monotonic expiry deadline.
        deadline_mono_ms: u64,
        /// Caller-supplied monotonic clock.
        now_mono_ms: u64,
    },
    /// Public key was a weak/small-order/torsion Ed25519 point.
    WeakPublicKey {
        /// Field carrying the weak public key.
        field: &'static str,
    },
    /// Public key was invalid or non-canonical.
    InvalidPublicKey {
        /// Field carrying the invalid public key.
        field: &'static str,
    },
    /// Underlying `id-core::jini_lease` verification error.
    Core(LeaseError),
    /// Underlying `agent_delegation` verification refusal.
    DelegationRefused(DelegationRefusal),
    /// Attached lease TTL exceeded the underlying agent delegation lifetime.
    LeaseExceedsDelegationLifetime {
        /// Lease token's `granted_ttl_ms`.
        lease_ttl_ms: u64,
        /// Underlying agent delegation lifetime in milliseconds.
        delegation_lifetime_ms: u64,
    },
    /// Underlying `SessionCapabilityAgreement` failed integrity verification.
    InvalidSessionAgreement(AgreementVerificationError),
    /// Underlying `SessionCapInspection` failed verification.
    InvalidSessionInspection(InspectionError),
    /// Session agreement `agreed_at_seq` was older than required minimum sequence.
    StaleSessionAgreementSeq {
        /// Sequence recorded in the agreement.
        agreed_at_seq: u64,
        /// Caller's minimum acceptable sequence.
        min_agreed_at_seq: u64,
    },
}

impl LeasePolicyError {
    /// Stable machine-readable error code for audit logging and telemetry.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::LocalOwnershipCannotExpire { .. } => "local_ownership_cannot_expire",
            Self::InvalidPolicy { .. } => "invalid_policy",
            Self::DomainScopeMismatch { .. } => "domain_scope_mismatch",
            Self::ZeroRequestedTtl => "zero_requested_ttl",
            Self::RequestedTtlBelowMin { .. } => "requested_ttl_below_min",
            Self::BatchSizeOutOfBounds { .. } => "batch_size_out_of_bounds",
            Self::TtlBelowPolicyMin { .. } => "ttl_below_policy_min",
            Self::TtlExceedsPolicyMax { .. } => "ttl_exceeds_policy_max",
            Self::InvalidRenewCeiling { .. } => "invalid_renew_ceiling",
            Self::NonRenewableCarriesRenewalFields { .. } => "non_renewable_carries_renewal_fields",
            Self::LeaseNotRenewable { .. } => "lease_not_renewable",
            Self::RenewalDelegationForbidden { .. } => "renewal_delegation_forbidden",
            Self::RenewalDelegationDepthExceeded { .. } => "renewal_delegation_depth_exceeded",
            Self::DelegateNotAuthorized => "delegate_not_authorized",
            Self::DelegateBindingMismatch => "delegate_binding_mismatch",
            Self::DelegateTtlWidening { .. } => "delegate_ttl_widening",
            Self::DelegateExpired { .. } => "delegate_expired",
            Self::GrantorMismatch => "grantor_mismatch",
            Self::HolderMismatch => "holder_mismatch",
            Self::ScopeDigestMismatch => "scope_digest_mismatch",
            Self::LeaseRevoked { .. } => "lease_revoked",
            Self::StaleLeaseEpoch { .. } => "stale_lease_epoch",
            Self::WindowTokenMismatch => "window_token_mismatch",
            Self::ClockBeforeWindowAnchor { .. } => "clock_before_window_anchor",
            Self::LeaseExpired { .. } => "lease_expired",
            Self::WeakPublicKey { .. } => "weak_public_key",
            Self::InvalidPublicKey { .. } => "invalid_public_key",
            Self::Core(_) => "core_lease_error",
            Self::DelegationRefused(_) => "delegation_refused",
            Self::LeaseExceedsDelegationLifetime { .. } => "lease_exceeds_delegation_lifetime",
            Self::InvalidSessionAgreement(_) => "invalid_session_agreement",
            Self::InvalidSessionInspection(_) => "invalid_session_inspection",
            Self::StaleSessionAgreementSeq { .. } => "stale_session_agreement_seq",
        }
    }
}

impl fmt::Display for LeasePolicyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LocalOwnershipCannotExpire { scope } => write!(
                f,
                "local ownership scope `{scope}` is permanently non-expiring and cannot carry a lease"
            ),
            Self::InvalidPolicy { domain, violation } => {
                write!(f, "invalid lease policy for domain `{domain}`: {violation}")
            }
            Self::DomainScopeMismatch {
                scope,
                expected,
                actual,
            } => write!(
                f,
                "scope `{scope}` requires domain `{expected}`, but token carried `{actual}`"
            ),
            Self::ZeroRequestedTtl => f.write_str("requested lease TTL must be > 0 ms"),
            Self::RequestedTtlBelowMin {
                domain,
                requested_ttl_ms,
                min_ttl_ms,
            } => write!(
                f,
                "requested TTL {requested_ttl_ms} ms is below domain `{domain}` minimum {min_ttl_ms} ms"
            ),
            Self::BatchSizeOutOfBounds {
                domain,
                batch_len,
                max_batch_size,
            } => write!(
                f,
                "batch size {batch_len} outside 1..={max_batch_size} for domain `{domain}`"
            ),
            Self::TtlBelowPolicyMin {
                domain,
                granted_ttl_ms,
                min_ttl_ms,
            } => write!(
                f,
                "token TTL {granted_ttl_ms} ms is below domain `{domain}` minimum {min_ttl_ms} ms"
            ),
            Self::TtlExceedsPolicyMax {
                domain,
                granted_ttl_ms,
                max_ttl_ms,
            } => write!(
                f,
                "token TTL {granted_ttl_ms} ms exceeds domain `{domain}` maximum {max_ttl_ms} ms"
            ),
            Self::InvalidRenewCeiling {
                domain,
                max_renew_ttl_ms,
                min_ttl_ms,
                max_ttl_ms,
            } => write!(
                f,
                "token max_renew_ttl_ms {max_renew_ttl_ms} ms outside {min_ttl_ms}..={max_ttl_ms} for domain `{domain}`"
            ),
            Self::NonRenewableCarriesRenewalFields { .. } => {
                f.write_str("non-renewable lease token carries renewal fields")
            }
            Self::LeaseNotRenewable { .. } => f.write_str("lease token is not renewable"),
            Self::RenewalDelegationForbidden { domain } => {
                write!(f, "renewal delegation is forbidden for domain `{domain}`")
            }
            Self::RenewalDelegationDepthExceeded {
                domain,
                depth,
                max_depth,
            } => write!(
                f,
                "renewal delegation depth {depth} exceeds domain `{domain}` maximum {max_depth}"
            ),
            Self::DelegateNotAuthorized => f.write_str("renewal delegate key is not authorized"),
            Self::DelegateBindingMismatch => {
                f.write_str("renewal delegate does not match lease token binding")
            }
            Self::DelegateTtlWidening {
                delegate_max_ttl_ms,
                effective_ceiling_ms,
            } => write!(
                f,
                "delegate max_renew_ttl_ms ({delegate_max_ttl_ms} ms) exceeds ceiling ({effective_ceiling_ms} ms)"
            ),
            Self::DelegateExpired {
                deadline_mono_ms,
                now_mono_ms,
            } => write!(
                f,
                "renewal delegate expired at {deadline_mono_ms} ms (now {now_mono_ms} ms)"
            ),
            Self::GrantorMismatch => {
                f.write_str("lease token issuer does not match expected grantor")
            }
            Self::HolderMismatch => {
                f.write_str("lease token holder does not match expected holder")
            }
            Self::ScopeDigestMismatch => {
                f.write_str("lease token scope_digest does not match expected scope digest")
            }
            Self::LeaseRevoked { .. } => f.write_str("lease has been revoked or cancelled"),
            Self::StaleLeaseEpoch { presented, active } => {
                write!(
                    f,
                    "stale lease epoch {presented} (active fence epoch {active})"
                )
            }
            Self::WindowTokenMismatch => {
                f.write_str("local lease window is invalid or exceeds token granted_ttl_ms")
            }
            Self::ClockBeforeWindowAnchor {
                anchor_mono_ms,
                now_mono_ms,
            } => write!(
                f,
                "monotonic clock {now_mono_ms} ms precedes window anchor {anchor_mono_ms} ms"
            ),
            Self::LeaseExpired {
                deadline_mono_ms,
                now_mono_ms,
                ..
            } => write!(
                f,
                "lease expired at {deadline_mono_ms} ms (now {now_mono_ms} ms)"
            ),
            Self::WeakPublicKey { field } => {
                write!(f, "weak or torsion Ed25519 public key in field `{field}`")
            }
            Self::InvalidPublicKey { field } => {
                write!(f, "invalid Ed25519 public key in field `{field}`")
            }
            Self::Core(err) => write!(f, "core lease error: {err}"),
            Self::DelegationRefused(refusal) => {
                write!(f, "agent delegation refused: {}", refusal.code())
            }
            Self::LeaseExceedsDelegationLifetime {
                lease_ttl_ms,
                delegation_lifetime_ms,
            } => write!(
                f,
                "lease TTL {lease_ttl_ms} ms exceeds agent delegation lifetime {delegation_lifetime_ms} ms"
            ),
            Self::InvalidSessionAgreement(err) => write!(f, "invalid session agreement: {err}"),
            Self::InvalidSessionInspection(err) => write!(f, "invalid session inspection: {err}"),
            Self::StaleSessionAgreementSeq {
                agreed_at_seq,
                min_agreed_at_seq,
            } => write!(
                f,
                "session agreement agreed_at_seq {agreed_at_seq} is below required minimum {min_agreed_at_seq}"
            ),
        }
    }
}

impl std::error::Error for LeasePolicyError {}

/// Per-domain distributed leasing policy parameters (`IDEA-0542`, Track A §4.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DomainLeasePolicy {
    /// Minimum acceptable lease duration in milliseconds (`> 0`).
    pub min_ttl_ms: u64,
    /// Default granted TTL when a requestor omits a specific duration.
    pub default_ttl_ms: u64,
    /// Maximum granted or renewed TTL in milliseconds (`<= MAX_POLICY_TTL_MS`).
    pub max_ttl_ms: u64,
    /// Minimum safety margin before expiry at which renewal should begin (`0 < margin < min_ttl_ms`).
    pub min_renewal_margin_ms: u64,
    /// Maximum delegated renewal depth (`0` forbids third-party delegation; `<= MAX_POLICY_RENEWAL_DELEGATION_DEPTH`).
    pub max_renewal_delegation_depth: u8,
    /// Maximum entries allowed in one `LeaseMap` batch (`1..=MAX_POLICY_BATCH_SIZE`).
    pub max_batch_size: usize,
}

impl DomainLeasePolicy {
    /// Validate all invariants of this domain policy fail-closed.
    pub const fn validate(&self, domain: LeaseDomain) -> Result<(), LeasePolicyError> {
        if self.min_ttl_ms == 0 {
            return Err(LeasePolicyError::InvalidPolicy {
                domain,
                violation: PolicyViolation::ZeroMinTtl,
            });
        }
        if self.max_ttl_ms > MAX_POLICY_TTL_MS {
            return Err(LeasePolicyError::InvalidPolicy {
                domain,
                violation: PolicyViolation::MaxTtlExceedsCeiling {
                    max_ttl_ms: self.max_ttl_ms,
                    ceiling_ms: MAX_POLICY_TTL_MS,
                },
            });
        }
        if self.min_ttl_ms > self.default_ttl_ms {
            return Err(LeasePolicyError::InvalidPolicy {
                domain,
                violation: PolicyViolation::DefaultBelowMin {
                    min_ttl_ms: self.min_ttl_ms,
                    default_ttl_ms: self.default_ttl_ms,
                },
            });
        }
        if self.default_ttl_ms > self.max_ttl_ms {
            return Err(LeasePolicyError::InvalidPolicy {
                domain,
                violation: PolicyViolation::DefaultExceedsMax {
                    default_ttl_ms: self.default_ttl_ms,
                    max_ttl_ms: self.max_ttl_ms,
                },
            });
        }
        if self.min_renewal_margin_ms == 0 {
            return Err(LeasePolicyError::InvalidPolicy {
                domain,
                violation: PolicyViolation::ZeroRenewalMargin,
            });
        }
        if self.min_renewal_margin_ms >= self.max_ttl_ms {
            return Err(LeasePolicyError::InvalidPolicy {
                domain,
                violation: PolicyViolation::RenewalMarginExceedsMax {
                    min_renewal_margin_ms: self.min_renewal_margin_ms,
                    max_ttl_ms: self.max_ttl_ms,
                },
            });
        }
        if self.min_renewal_margin_ms >= self.min_ttl_ms {
            return Err(LeasePolicyError::InvalidPolicy {
                domain,
                violation: PolicyViolation::RenewalMarginExceedsMin {
                    min_renewal_margin_ms: self.min_renewal_margin_ms,
                    min_ttl_ms: self.min_ttl_ms,
                },
            });
        }
        if self.max_renewal_delegation_depth > MAX_POLICY_RENEWAL_DELEGATION_DEPTH {
            return Err(LeasePolicyError::InvalidPolicy {
                domain,
                violation: PolicyViolation::DelegationDepthExceedsCeiling {
                    depth: self.max_renewal_delegation_depth,
                    ceiling: MAX_POLICY_RENEWAL_DELEGATION_DEPTH,
                },
            });
        }
        if self.max_batch_size == 0 {
            return Err(LeasePolicyError::InvalidPolicy {
                domain,
                violation: PolicyViolation::ZeroBatchSize,
            });
        }
        if self.max_batch_size > MAX_POLICY_BATCH_SIZE {
            return Err(LeasePolicyError::InvalidPolicy {
                domain,
                violation: PolicyViolation::BatchSizeExceedsCeiling {
                    max_batch_size: self.max_batch_size,
                    ceiling: MAX_POLICY_BATCH_SIZE,
                },
            });
        }
        Ok(())
    }

    /// Monotonic offset after acquisition when renewal should begin.
    pub const fn recommended_renew_after_ms(&self, granted_ttl_ms: u64) -> u64 {
        granted_ttl_ms.saturating_sub(self.min_renewal_margin_ms)
    }

    /// Returns `true` when `remaining_ms` has entered the configured renewal window.
    pub const fn is_within_renewal_window(&self, remaining_ms: u64) -> bool {
        remaining_ms <= self.min_renewal_margin_ms
    }

    /// Returns `true` iff this domain allows third-party [`LeaseRenewalDelegate`] relays.
    pub const fn allows_renewal_delegation(&self) -> bool {
        self.max_renewal_delegation_depth > 0
    }
}

/// Result of policy-enforced single-round lease negotiation (`LE.2.1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NegotiatedLeaseTerms {
    /// Lease-eligible ownership scope.
    pub scope: OwnershipScope,
    /// Mapped wire [`LeaseDomain`].
    pub domain: LeaseDomain,
    /// Granted relative TTL in ms (`min_ttl_ms <= granted_ttl_ms <= min(requested, max_ttl_ms)`).
    pub granted_ttl_ms: u64,
    /// Whether the lease may be renewed.
    pub renewable: bool,
    /// Per-renewal ceiling (`policy.max_ttl_ms` when `renewable`, `0` otherwise).
    pub max_renew_ttl_ms: u64,
    /// Monotonic offset after acquisition when renewal should begin.
    pub recommended_renew_after_ms: u64,
}

/// Caller-supplied local verification context for [`LeasePolicyTable::verify_token_for_scope`].
///
/// Pure and ambient-clock-free: `now_mono_ms` is supplied explicitly by the caller.
#[derive(Clone, Copy, Debug)]
pub struct LeaseCheckContext<'a> {
    /// Local monotonic deadline window anchored when this lease was accepted.
    pub window: &'a LocalLeaseWindow,
    /// Monotonic epoch fence guarding against delayed old-epoch operations.
    pub fence: &'a LeaseFence,
    /// Caller-supplied local monotonic clock in milliseconds.
    pub now_mono_ms: u64,
    /// `true` if this `lease_id` has been explicitly cancelled or revoked.
    pub is_revoked: bool,
    /// Optional pinned grantor Ed25519 public key.
    pub expected_grantor: Option<[u8; 32]>,
    /// Optional pinned holder Ed25519 public key.
    pub expected_holder: Option<[u8; 32]>,
    /// Optional pinned 32-byte BLAKE3 `scope_digest`.
    pub expected_scope_digest: Option<[u8; 32]>,
}

/// Verified lease attachment metadata returned on success.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VerifiedLeaseAttachment {
    /// Verified lease-eligible ownership scope.
    pub scope: OwnershipScope,
    /// Verified wire lease domain.
    pub domain: LeaseDomain,
    /// Lease identifier bytes.
    pub lease_id: [u8; 16],
    /// Verified fencing epoch.
    pub epoch: u64,
    /// Remaining monotonic lifetime in milliseconds (`>= 1`).
    pub remaining_ms: u64,
    /// `true` when `remaining_ms <= policy.min_renewal_margin_ms`.
    pub renewal_due: bool,
}

/// Exhaustive per-[`LeaseDomain`] policy table (`IDEA-0542`, Track A §4.6).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeasePolicyTable {
    /// Policy for [`LeaseDomain::Capability`] (`OwnershipScope::DelegatedCapability`).
    pub capability: DomainLeasePolicy,
    /// Policy for [`LeaseDomain::GrantHold`] (`OwnershipScope::GrantHold`).
    pub grant_hold: DomainLeasePolicy,
    /// Policy for [`LeaseDomain::WorldSession`] (`OwnershipScope::WorldSession`).
    pub world_session: DomainLeasePolicy,
    /// Policy for [`LeaseDomain::WriteEpoch`] (`OwnershipScope::WriteEpoch`).
    pub write_epoch: DomainLeasePolicy,
    /// Policy for [`LeaseDomain::NamespaceReg`] (`OwnershipScope::NamespaceRegistration`).
    pub namespace_reg: DomainLeasePolicy,
}

impl LeasePolicyTable {
    /// Track A §4.6-grounded default leasing policy table across all 5 domains.
    pub const fn default_policy() -> Self {
        Self {
            capability: DomainLeasePolicy {
                min_ttl_ms: 60_000,        // 1m
                default_ttl_ms: 3_600_000, // 1h (matches agent_delegation::DEFAULT_LIFETIME_SECS)
                max_ttl_ms: 14_400_000,    // 4h (matches agent_delegation::MAX_LIFETIME_SECS)
                min_renewal_margin_ms: 30_000,
                max_renewal_delegation_depth: 1,
                max_batch_size: 128,
            },
            grant_hold: DomainLeasePolicy {
                min_ttl_ms: 10_000,      // 10s
                default_ttl_ms: 300_000, // 5m
                max_ttl_ms: 3_600_000,   // 1h
                min_renewal_margin_ms: 5_000,
                max_renewal_delegation_depth: 0, // forbids silent third-party escrow renewal
                max_batch_size: 64,
            },
            world_session: DomainLeasePolicy {
                min_ttl_ms: 15_000,     // 15s
                default_ttl_ms: 60_000, // 60s
                max_ttl_ms: 3_600_000,  // 60m
                min_renewal_margin_ms: 5_000,
                max_renewal_delegation_depth: 1,
                max_batch_size: 256,
            },
            write_epoch: DomainLeasePolicy {
                min_ttl_ms: 5_000,      // 5s
                default_ttl_ms: 15_000, // 15s
                max_ttl_ms: 60_000,     // 60s
                min_renewal_margin_ms: 2_000,
                max_renewal_delegation_depth: 0, // forbids delegated keepalive on split-brain writer
                max_batch_size: 32,
            },
            namespace_reg: DomainLeasePolicy {
                min_ttl_ms: 300_000,           // 5m
                default_ttl_ms: 86_400_000,    // 24h
                max_ttl_ms: 2_592_000_000,     // 30d
                min_renewal_margin_ms: 60_000, // 1m
                max_renewal_delegation_depth: 1,
                max_batch_size: 256,
            },
        }
    }

    /// Validate all five domain policies deterministically.
    pub fn validate(&self) -> Result<(), LeasePolicyError> {
        self.capability.validate(LeaseDomain::Capability)?;
        self.grant_hold.validate(LeaseDomain::GrantHold)?;
        self.world_session.validate(LeaseDomain::WorldSession)?;
        self.write_epoch.validate(LeaseDomain::WriteEpoch)?;
        self.namespace_reg.validate(LeaseDomain::NamespaceReg)?;
        Ok(())
    }

    /// Look up the policy governing `domain`.
    pub const fn policy_for_domain(&self, domain: LeaseDomain) -> &DomainLeasePolicy {
        match domain {
            LeaseDomain::Capability => &self.capability,
            LeaseDomain::GrantHold => &self.grant_hold,
            LeaseDomain::WorldSession => &self.world_session,
            LeaseDomain::WriteEpoch => &self.write_epoch,
            LeaseDomain::NamespaceReg => &self.namespace_reg,
        }
    }

    /// Look up the policy governing `scope`, failing closed FIRST on local ownership scopes.
    pub fn policy_for_scope(
        &self,
        scope: OwnershipScope,
    ) -> Result<&DomainLeasePolicy, LeasePolicyError> {
        let domain = scope.require_lease_domain()?;
        Ok(self.policy_for_domain(domain))
    }

    /// Atomically replace the policy for `domain` only after full validation succeeds.
    pub fn set_domain_policy(
        &mut self,
        domain: LeaseDomain,
        policy: DomainLeasePolicy,
    ) -> Result<(), LeasePolicyError> {
        policy.validate(domain)?;
        match domain {
            LeaseDomain::Capability => self.capability = policy,
            LeaseDomain::GrantHold => self.grant_hold = policy,
            LeaseDomain::WorldSession => self.world_session = policy,
            LeaseDomain::WriteEpoch => self.write_epoch = policy,
            LeaseDomain::NamespaceReg => self.namespace_reg = policy,
        }
        Ok(())
    }

    /// Validate a `LeaseMap` batch size against `scope`'s domain policy.
    pub fn validate_batch_size(
        &self,
        scope: OwnershipScope,
        batch_len: usize,
    ) -> Result<(), LeasePolicyError> {
        let domain = scope.require_lease_domain()?;
        self.validate()?;
        let policy = self.policy_for_domain(domain);
        if batch_len == 0 || batch_len > policy.max_batch_size {
            return Err(LeasePolicyError::BatchSizeOutOfBounds {
                domain,
                batch_len,
                max_batch_size: policy.max_batch_size,
            });
        }
        Ok(())
    }

    /// Policy-enforced single-round negotiation (`LE.2.1`).
    ///
    /// Rejects local ownership scopes FIRST, rejects `Some(0)` and `< min_ttl_ms`
    /// (never clamps up), and clamps `> max_ttl_ms` (including `u64::MAX`) down
    /// to `policy.max_ttl_ms`.
    pub fn negotiate_for_scope(
        &self,
        scope: OwnershipScope,
        requested_ttl_ms: Option<u64>,
        renewable: bool,
    ) -> Result<NegotiatedLeaseTerms, LeasePolicyError> {
        let domain = scope.require_lease_domain()?;
        self.validate()?;
        let policy = self.policy_for_domain(domain);
        let granted_ttl_ms = match requested_ttl_ms {
            None => policy.default_ttl_ms,
            Some(0) => return Err(LeasePolicyError::ZeroRequestedTtl),
            Some(req) if req < policy.min_ttl_ms => {
                return Err(LeasePolicyError::RequestedTtlBelowMin {
                    domain,
                    requested_ttl_ms: req,
                    min_ttl_ms: policy.min_ttl_ms,
                });
            }
            Some(req) => req.min(policy.max_ttl_ms),
        };
        let max_renew_ttl_ms = if renewable { policy.max_ttl_ms } else { 0 };
        Ok(NegotiatedLeaseTerms {
            scope,
            domain,
            granted_ttl_ms,
            renewable,
            max_renew_ttl_ms,
            recommended_renew_after_ms: policy.recommended_renew_after_ms(granted_ttl_ms),
        })
    }

    /// Validate a direct renewal request for `token` under `scope`, returning the
    /// clamped renewal TTL in milliseconds.
    pub fn validate_renewal_request_for_scope(
        &self,
        scope: OwnershipScope,
        token: &LeaseToken,
        requested_ttl_ms: Option<u64>,
    ) -> Result<u64, LeasePolicyError> {
        let expected_domain = scope.require_lease_domain()?;
        self.validate()?;
        if token.domain() != expected_domain {
            return Err(LeasePolicyError::DomainScopeMismatch {
                scope,
                expected: expected_domain,
                actual: token.domain(),
            });
        }
        token.verify().map_err(LeasePolicyError::Core)?;
        if !token.renewable() {
            return Err(LeasePolicyError::LeaseNotRenewable {
                lease_id: *token.lease_id().as_bytes(),
            });
        }
        let policy = self.policy_for_domain(expected_domain);
        if token.max_renew_ttl_ms() < policy.min_ttl_ms
            || token.max_renew_ttl_ms() > policy.max_ttl_ms
        {
            return Err(LeasePolicyError::InvalidRenewCeiling {
                domain: expected_domain,
                max_renew_ttl_ms: token.max_renew_ttl_ms(),
                min_ttl_ms: policy.min_ttl_ms,
                max_ttl_ms: policy.max_ttl_ms,
            });
        }
        let effective_cap = token.max_renew_ttl_ms().min(policy.max_ttl_ms);
        clamp_requested_renewal(requested_ttl_ms, policy, expected_domain, effective_cap)
    }

    /// Validate a single depth-1 [`LeaseRenewalDelegate`] under `scope` against
    /// policy depth limits, token binding, non-widening TTL, and outer delegate
    /// window expiry.
    pub fn validate_renewal_delegate_for_scope(
        &self,
        scope: OwnershipScope,
        token: &LeaseToken,
        delegate: &LeaseRenewalDelegate,
        delegate_window: &LocalLeaseWindow,
        requested_renew_ttl_ms: Option<u64>,
        now_mono_ms: u64,
    ) -> Result<u64, LeasePolicyError> {
        self.validate_renewal_delegate_chain_for_scope(
            scope,
            token,
            std::slice::from_ref(delegate),
            std::slice::from_ref(delegate_window),
            requested_renew_ttl_ms,
            now_mono_ms,
        )
    }

    /// Validate a multi-hop [`LeaseRenewalDelegate`] chain and its per-link outer
    /// [`LocalLeaseWindow`]s under `scope`, returning the clamped renewal TTL.
    pub fn validate_renewal_delegate_chain_for_scope(
        &self,
        scope: OwnershipScope,
        token: &LeaseToken,
        chain: &[LeaseRenewalDelegate],
        delegate_windows: &[LocalLeaseWindow],
        requested_renew_ttl_ms: Option<u64>,
        now_mono_ms: u64,
    ) -> Result<u64, LeasePolicyError> {
        let expected_domain = scope.require_lease_domain()?;
        self.validate()?;
        let policy = self.policy_for_domain(expected_domain);
        if token.domain() != expected_domain {
            return Err(LeasePolicyError::DomainScopeMismatch {
                scope,
                expected: expected_domain,
                actual: token.domain(),
            });
        }
        if policy.max_renewal_delegation_depth == 0 {
            return Err(LeasePolicyError::RenewalDelegationForbidden {
                domain: expected_domain,
            });
        }
        let depth_u8 = u8::try_from(chain.len()).unwrap_or(u8::MAX);
        if chain.is_empty() || chain.len() > usize::from(policy.max_renewal_delegation_depth) {
            return Err(LeasePolicyError::RenewalDelegationDepthExceeded {
                domain: expected_domain,
                depth: depth_u8,
                max_depth: policy.max_renewal_delegation_depth,
            });
        }
        if delegate_windows.len() != chain.len() {
            return Err(LeasePolicyError::WindowTokenMismatch);
        }

        token.verify().map_err(LeasePolicyError::Core)?;
        if !token.renewable() {
            return Err(LeasePolicyError::LeaseNotRenewable {
                lease_id: *token.lease_id().as_bytes(),
            });
        }
        if token.max_renew_ttl_ms() < policy.min_ttl_ms
            || token.max_renew_ttl_ms() > policy.max_ttl_ms
        {
            return Err(LeasePolicyError::InvalidRenewCeiling {
                domain: expected_domain,
                max_renew_ttl_ms: token.max_renew_ttl_ms(),
                min_ttl_ms: policy.min_ttl_ms,
                max_ttl_ms: policy.max_ttl_ms,
            });
        }

        // Check pinned delegate authorization explicitly before chain verification
        // so unauthorized delegates map cleanly to `DelegateNotAuthorized`.
        if let Some(pinned) = token.renewer_delegate_pk()
            && chain[0].spec.delegate_pk != pinned
        {
            return Err(LeasePolicyError::DelegateNotAuthorized);
        }

        // Check per-link widening against token & policy ceilings before delegating to core.
        let policy_and_token_cap = token.max_renew_ttl_ms().min(policy.max_ttl_ms);
        for link in chain {
            if link.spec.max_renew_ttl_ms > policy_and_token_cap {
                return Err(LeasePolicyError::DelegateTtlWidening {
                    delegate_max_ttl_ms: link.spec.max_renew_ttl_ms,
                    effective_ceiling_ms: policy_and_token_cap,
                });
            }
        }

        let leaf =
            LeaseRenewalDelegate::verify_chain(chain, token, policy.max_renewal_delegation_depth)
                .map_err(|err| {
                map_delegate_core_err(err, expected_domain, policy.max_renewal_delegation_depth)
            })?;

        // Validate every link's outer LocalLeaseWindow consistency & expiry.
        for (link, win) in chain.iter().zip(delegate_windows.iter()) {
            if win.validate().is_err() || win.granted_ttl_ms() > link.spec.delegate_ttl_ms {
                return Err(LeasePolicyError::WindowTokenMismatch);
            }
            if now_mono_ms < win.granted_at_mono_ms() {
                return Err(LeasePolicyError::ClockBeforeWindowAnchor {
                    anchor_mono_ms: win.granted_at_mono_ms(),
                    now_mono_ms,
                });
            }
            if !win.is_active_at(now_mono_ms) {
                return Err(LeasePolicyError::DelegateExpired {
                    deadline_mono_ms: win.deadline_mono_ms(),
                    now_mono_ms,
                });
            }
        }

        let effective_cap = leaf
            .spec
            .max_renew_ttl_ms
            .min(token.max_renew_ttl_ms())
            .min(policy.max_ttl_ms);
        if effective_cap < policy.min_ttl_ms {
            return Err(LeasePolicyError::TtlBelowPolicyMin {
                domain: expected_domain,
                granted_ttl_ms: effective_cap,
                min_ttl_ms: policy.min_ttl_ms,
            });
        }
        clamp_requested_renewal(
            requested_renew_ttl_ms,
            policy,
            expected_domain,
            effective_cap,
        )
    }

    /// Verify a signed [`LeaseToken`] for attachment to `scope` under caller-supplied
    /// monotonic window, epoch fence, revocation status, and optional principal/scope pins.
    pub fn verify_token_for_scope(
        &self,
        scope: OwnershipScope,
        token: &LeaseToken,
        ctx: &LeaseCheckContext<'_>,
    ) -> Result<VerifiedLeaseAttachment, LeasePolicyError> {
        let expected_domain = scope.require_lease_domain()?;
        self.validate()?;
        let policy = self.policy_for_domain(expected_domain);

        if token.domain() != expected_domain {
            return Err(LeasePolicyError::DomainScopeMismatch {
                scope,
                expected: expected_domain,
                actual: token.domain(),
            });
        }

        token.verify().map_err(LeasePolicyError::Core)?;

        if let Some(expected_grantor) = ctx.expected_grantor
            && !ct_eq_32(token.issuer_pk(), &expected_grantor)
        {
            return Err(LeasePolicyError::GrantorMismatch);
        }
        if let Some(expected_holder) = ctx.expected_holder
            && !ct_eq_32(token.holder_pk(), &expected_holder)
        {
            return Err(LeasePolicyError::HolderMismatch);
        }
        if let Some(expected_digest) = ctx.expected_scope_digest
            && !ct_eq_32(token.scope_digest(), &expected_digest)
        {
            return Err(LeasePolicyError::ScopeDigestMismatch);
        }

        if token.granted_ttl_ms() < policy.min_ttl_ms {
            return Err(LeasePolicyError::TtlBelowPolicyMin {
                domain: expected_domain,
                granted_ttl_ms: token.granted_ttl_ms(),
                min_ttl_ms: policy.min_ttl_ms,
            });
        }
        if token.granted_ttl_ms() > policy.max_ttl_ms {
            return Err(LeasePolicyError::TtlExceedsPolicyMax {
                domain: expected_domain,
                granted_ttl_ms: token.granted_ttl_ms(),
                max_ttl_ms: policy.max_ttl_ms,
            });
        }
        if token.renewable() {
            if token.max_renew_ttl_ms() < policy.min_ttl_ms
                || token.max_renew_ttl_ms() > policy.max_ttl_ms
            {
                return Err(LeasePolicyError::InvalidRenewCeiling {
                    domain: expected_domain,
                    max_renew_ttl_ms: token.max_renew_ttl_ms(),
                    min_ttl_ms: policy.min_ttl_ms,
                    max_ttl_ms: policy.max_ttl_ms,
                });
            }
            if token.renewer_delegate_pk().is_some() && policy.max_renewal_delegation_depth == 0 {
                return Err(LeasePolicyError::RenewalDelegationForbidden {
                    domain: expected_domain,
                });
            }
        } else if token.max_renew_ttl_ms() != 0 || token.renewer_delegate_pk().is_some() {
            return Err(LeasePolicyError::NonRenewableCarriesRenewalFields {
                lease_id: *token.lease_id().as_bytes(),
            });
        }

        if ctx.is_revoked {
            return Err(LeasePolicyError::LeaseRevoked {
                lease_id: *token.lease_id().as_bytes(),
            });
        }

        if let Err(err) = ctx.fence.check_epoch(token.epoch()) {
            return Err(match err {
                LeaseError::StaleEpoch { presented, active } => {
                    LeasePolicyError::StaleLeaseEpoch { presented, active }
                }
                other => LeasePolicyError::Core(other),
            });
        }

        if ctx.window.validate().is_err() || ctx.window.granted_ttl_ms() > token.granted_ttl_ms() {
            return Err(LeasePolicyError::WindowTokenMismatch);
        }
        if ctx.now_mono_ms < ctx.window.granted_at_mono_ms() {
            return Err(LeasePolicyError::ClockBeforeWindowAnchor {
                anchor_mono_ms: ctx.window.granted_at_mono_ms(),
                now_mono_ms: ctx.now_mono_ms,
            });
        }
        if !ctx.window.is_active_at(ctx.now_mono_ms) {
            return Err(LeasePolicyError::LeaseExpired {
                lease_id: *token.lease_id().as_bytes(),
                deadline_mono_ms: ctx.window.deadline_mono_ms(),
                now_mono_ms: ctx.now_mono_ms,
            });
        }

        let remaining_ms = ctx.window.remaining_ms(ctx.now_mono_ms);
        Ok(VerifiedLeaseAttachment {
            scope,
            domain: expected_domain,
            lease_id: *token.lease_id().as_bytes(),
            epoch: token.epoch(),
            remaining_ms,
            renewal_due: policy.is_within_renewal_window(remaining_ms),
        })
    }
}

impl Default for LeasePolicyTable {
    fn default() -> Self {
        Self::default_policy()
    }
}

fn clamp_requested_renewal(
    requested_ttl_ms: Option<u64>,
    policy: &DomainLeasePolicy,
    domain: LeaseDomain,
    effective_cap: u64,
) -> Result<u64, LeasePolicyError> {
    let desired = match requested_ttl_ms {
        None => policy.default_ttl_ms,
        Some(0) => return Err(LeasePolicyError::ZeroRequestedTtl),
        Some(req) if req < policy.min_ttl_ms => {
            return Err(LeasePolicyError::RequestedTtlBelowMin {
                domain,
                requested_ttl_ms: req,
                min_ttl_ms: policy.min_ttl_ms,
            });
        }
        Some(req) => req,
    };
    let granted = desired.min(effective_cap);
    if granted < policy.min_ttl_ms {
        return Err(LeasePolicyError::TtlBelowPolicyMin {
            domain,
            granted_ttl_ms: granted,
            min_ttl_ms: policy.min_ttl_ms,
        });
    }
    Ok(granted)
}

fn map_delegate_core_err(err: LeaseError, domain: LeaseDomain, max_depth: u8) -> LeasePolicyError {
    match err {
        LeaseError::DelegationDepthExceeded { depth, .. } => {
            LeasePolicyError::RenewalDelegationDepthExceeded {
                domain,
                depth,
                max_depth,
            }
        }
        LeaseError::DelegateWidening {
            child_ms,
            parent_ms,
            ..
        } => LeasePolicyError::DelegateTtlWidening {
            delegate_max_ttl_ms: child_ms,
            effective_ceiling_ms: parent_ms,
        },
        LeaseError::DelegateMismatch { .. } => LeasePolicyError::DelegateBindingMismatch,
        other => LeasePolicyError::Core(other),
    }
}

/// Constant-time 32-byte digest/key equality comparison.
pub(crate) fn ct_eq_32(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut diff = 0_u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod serde_tests {
    use super::*;

    #[test]
    fn domain_lease_policy_round_trips_and_rejects_unknown_fields() {
        let table = LeasePolicyTable::default_policy();
        let policy = table.capability;
        let json = serde_json::to_string(&policy).expect("serialize DomainLeasePolicy");
        let parsed: DomainLeasePolicy =
            serde_json::from_str(&json).expect("deserialize DomainLeasePolicy");
        assert_eq!(parsed, policy);

        let mut val = serde_json::to_value(policy).expect("to_value DomainLeasePolicy");
        val.as_object_mut()
            .expect("object")
            .insert("max_ttl_secs".to_string(), serde_json::json!(60));
        assert!(serde_json::from_value::<DomainLeasePolicy>(val).is_err());
    }

    #[test]
    fn lease_policy_table_round_trips_and_rejects_unknown_fields() {
        let table = LeasePolicyTable::default_policy();
        let json = serde_json::to_string(&table).expect("serialize LeasePolicyTable");
        let parsed: LeasePolicyTable =
            serde_json::from_str(&json).expect("deserialize LeasePolicyTable");
        assert_eq!(parsed, table);

        let mut val = serde_json::to_value(&table).expect("to_value LeasePolicyTable");
        val.as_object_mut()
            .expect("object")
            .insert("unknown_domain".to_string(), serde_json::json!({}));
        assert!(serde_json::from_value::<LeasePolicyTable>(val).is_err());
    }
}
