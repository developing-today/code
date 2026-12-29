//! Unified Jini-style distributed leasing contract (`IDEA-0542`, Track A §§4.5–4.6).
//!
//! This module implements a signed, clock-skew-immune distributed leasing
//! primitive shared across passed-in capabilities, economic grant holds,
//! live world sessions, epoch-fenced write leases, and global namespace
//! registrations:
//!
//! - **Wire-Relative Durations (`Lease.DURATION`):** Every wire structure
//!   ([`LeaseRequest`], [`LeaseGrant`], [`LeaseToken`], [`LeaseCancelled`],
//!   [`LeaseRenewalDelegate`]) carries **zero wall-clock timestamps**. Peers
//!   with arbitrarily skewed clocks (`+/- 24h` or more) anchor received wire
//!   TTLs locally via [`LocalLeaseWindow`] using caller-supplied monotonic
//!   millisecond ticks (`now_mono_ms: u64`).
//! - **Zero Ambient Clocks:** This module never calls `SystemTime::now()`,
//!   `Instant::now()`, or `crate::time::unix_ms`.
//! - **Single-Round Negotiation (`LE.2.1`):** [`negotiate_lease`] validates
//!   every invariant atomically before mutating [`LeaseFence`] and clamps
//!   `granted_ttl_ms <= min(requested_ttl_ms, policy.max_ttl_ms)` minus any
//!   configured RTT safety margin.
//! - **Monotonic Epoch Fencing:** [`LeaseFence`] enforces strictly increasing
//!   `epoch: u64` fencing tokens, rejecting `0`, stale epochs (`< active_epoch`),
//!   and `u64::MAX` overflow fail-closed.
//! - **Batched Renewal & Idempotent Cancellation (`LE.2.2`):** [`LeaseMap`]
//!   supports bounded `renew_batch` (with duplicate detection, strict TTL
//!   clamping, monotonic epoch increments, and anti-reanchor delegate expiry
//!   tracking) and idempotent `cancel` / `cancel_all` emitting signed
//!   [`LeaseCancelled`] audit records.
//! - **Delegated Renewal-Only Authority (`LE.3.2`):** [`LeaseRenewalDelegate`]
//!   is structurally distinct from [`LeaseToken`] (`capabilities_exercisable` is
//!   always `false`), supports bounded monotonic attenuation chains, and cannot
//!   widen TTLs, mutate scopes, cancel leases, or exercise capabilities.
//! - **Strict Cryptography & Canonical CBOR:** Every Ed25519 key is validated
//!   via [`verify_lease_public_key`] (rejecting all 8 small-order/torsion points,
//!   mixed-order points, and non-canonical encodings) and every signature is
//!   checked via [`verify_ed25519_strict`] over disjoint NUL-terminated signing
//!   domains and closed canonical CBOR maps ([`crate::canonical_cbor`]).

mod codec;
mod map;
mod token;

use std::fmt;

use curve25519_dalek::edwards::CompressedEdwardsY;
use curve25519_dalek::scalar::Scalar;
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};

use crate::canonical_cbor::{CborError, Value};
use crate::graph::journal::JournalError;
use crate::graph::journal_batch::validate_ed25519_public_key;

pub use map::{
    CancelBatchOutcome, LeaseLifecycleState, LeaseMap, LeaseStateSnapshot, RenewBatchRequest,
    RenewBatchResponse, RenewEntryRequest, RenewOutcome, RenewalAuthority,
};
pub use token::{
    LeaseCancelled, LeaseCancelledRecord, LeaseRenewalDelegate, LeaseRenewalDelegateSpec,
    LeaseToken,
};

use codec::{CborFields, cbor_map, check_bounded_label, encode_cbor_map};

/// Wire schema version for all `id.lease.*` canonical CBOR records.
pub const LEASE_WIRE_VERSION: u64 = 1;

/// Domain-separation prefix for [`LeaseToken`] Ed25519 signature preimages.
pub const LEASE_TOKEN_SIGNING_DOMAIN: &[u8] = b"id.lease.v1\0";

/// Domain-separation prefix for [`LeaseCancelled`] Ed25519 signature preimages.
pub const LEASE_CANCEL_SIGNING_DOMAIN: &[u8] = b"id.lease.cancel.v1\0";

/// Domain-separation prefix for [`LeaseRenewalDelegate`] Ed25519 signature preimages.
pub const LEASE_DELEGATE_SIGNING_DOMAIN: &[u8] = b"id.lease.delegate.v1\0";

/// Domain-separation prefix for deterministic [`LeaseToken::token_digest`] BLAKE3 hashes.
pub const LEASE_TOKEN_DIGEST_DOMAIN: &[u8] = b"id.lease.token-digest.v1\0";

/// Domain-separation prefix for deterministic [`LeaseCancelled::cancel_digest`] BLAKE3 hashes.
pub const LEASE_CANCEL_DIGEST_DOMAIN: &[u8] = b"id.lease.cancel-digest.v1\0";

/// Domain-separation prefix for deterministic [`LeaseRenewalDelegate::delegate_digest`] BLAKE3 hashes.
pub const LEASE_DELEGATE_DIGEST_DOMAIN: &[u8] = b"id.lease.delegate-digest.v1\0";

/// Domain-separation prefix for [`LeaseId::derive_deterministic`].
const LEASE_ID_DERIVE_DOMAIN: &[u8] = b"id.lease.id-derive.v1\0";

/// Domain-separation prefix for [`scope_digest_for`].
const LEASE_SCOPE_DIGEST_DOMAIN: &[u8] = b"id.lease.scope-digest.v1\0";

/// Maximum byte length of `resource_id` (`1..=256`).
pub const MAX_RESOURCE_ID_BYTES: usize = 256;

/// Maximum byte length of `scope_id` (`1..=256`).
pub const MAX_SCOPE_ID_BYTES: usize = 256;

/// Maximum byte length of an optional cancellation `reason` (`1..=256`).
pub const MAX_CANCEL_REASON_BYTES: usize = 256;

/// Hard ceiling on entries in a single [`RenewBatchRequest`] or [`LeaseMap::cancel_all`] call.
pub const MAX_RENEW_BATCH_SIZE: usize = 256;

/// Hard protocol ceiling on any granted or delegated wire TTL (365 days in ms).
///
/// Per-domain policies in `id-caps::lease_policy` enforce tighter ceilings.
pub const MAX_LEASE_TTL_MS: u64 = 365 * 24 * 60 * 60 * 1_000;

/// Hard protocol ceiling on renewal delegation chain depth (`1..=8`).
pub const MAX_RENEWAL_DELEGATION_DEPTH: u8 = 8;

/// Maximum distinct renewal delegates tracked simultaneously per lease in [`LeaseMap`].
pub const MAX_DELEGATES_PER_LEASE: usize = 16;

/// Typed fail-closed errors returned across distributed leasing operations.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LeaseError {
    /// Canonical CBOR encoding or strict decoding failed.
    #[error("canonical CBOR error: {0}")]
    Cbor(#[from] CborError),

    /// Wire record schema version is unsupported.
    #[error("unsupported lease wire version {found} (expected {LEASE_WIRE_VERSION})")]
    UnsupportedVersion {
        /// Version encoded on the wire.
        found: u64,
    },

    /// A required field was missing from a canonical CBOR record.
    #[error("missing required field `{field}`")]
    MissingField {
        /// Name of the missing field.
        field: &'static str,
    },

    /// A wire record carried an unrecognized field (all fields are critical).
    #[error("unknown critical field `{field}`")]
    UnknownField {
        /// Name of the unexpected field.
        field: String,
    },

    /// A field failed structural, type, or bounds validation.
    #[error("invalid field `{field}`: {detail}")]
    InvalidField {
        /// Name of the offending field.
        field: &'static str,
        /// Human-readable validation detail.
        detail: String,
    },

    /// An unknown lease domain string or discriminant was encountered.
    #[error("unknown lease domain `{0}`")]
    UnknownDomain(String),

    /// The all-zero [`LeaseId`] is forbidden.
    #[error("lease_id cannot be all-zero")]
    ZeroLeaseId,

    /// Requested, granted, or delegated TTL was zero milliseconds.
    #[error("lease TTL must be greater than zero milliseconds")]
    ZeroTtl,

    /// Negotiation policy specified a zero maximum TTL.
    #[error("negotiation policy max_ttl_ms must be greater than zero")]
    ZeroMaxTtl,

    /// A TTL exceeded the protocol ceiling [`MAX_LEASE_TTL_MS`].
    #[error("lease TTL {ttl_ms} ms exceeds protocol ceiling {max_ms} ms")]
    TtlExceedsProtocolLimit {
        /// Offending TTL in milliseconds.
        ttl_ms: u64,
        /// Protocol ceiling in milliseconds.
        max_ms: u64,
    },

    /// Subtracting the RTT safety margin left zero milliseconds of usable TTL.
    #[error(
        "clamped TTL {clamped_ttl_ms} ms exhausted by RTT safety margin {rtt_safety_margin_ms} ms"
    )]
    TtlExhaustedByRttMargin {
        /// TTL after policy clamping.
        clamped_ttl_ms: u64,
        /// Configured RTT safety margin.
        rtt_safety_margin_ms: u64,
    },

    /// A non-renewable lease carried non-zero renewal ceiling or delegate key.
    #[error("non-renewable lease cannot carry max_renew_ttl_ms or renewer_delegate_pk")]
    InconsistentRenewability,

    /// Public key is a weak, small-order, or non-torsion-free Ed25519 point.
    #[error("weak or torsion Ed25519 public key in field `{field}`")]
    WeakKey {
        /// Field carrying the weak public key.
        field: &'static str,
    },

    /// Public key bytes are not a valid canonical Ed25519 point.
    #[error("invalid or non-canonical Ed25519 public key in field `{field}`")]
    InvalidPublicKey {
        /// Field carrying the invalid public key.
        field: &'static str,
    },

    /// Ed25519 strict signature verification failed (or non-canonical `R`/`s`).
    #[error("invalid Ed25519 signature")]
    InvalidSignature,

    /// Provided signing key does not match the record's signer/issuer public key.
    #[error("signing key does not match expected public key")]
    SigningKeyMismatch,

    /// Token issuer does not match the caller's expected issuer public key.
    #[error("lease token issuer does not match expected issuer")]
    IssuerMismatch,

    /// Epoch value `0` is never a valid active lease epoch.
    #[error("lease epoch must be >= 1")]
    InvalidEpoch,

    /// Presented epoch is older than the active fence epoch.
    #[error("stale lease epoch {presented} (active fence epoch is {active})")]
    StaleEpoch {
        /// Epoch presented by the caller or token.
        presented: u64,
        /// Current monotonic active epoch.
        active: u64,
    },

    /// Presented epoch is strictly ahead of the expected exact epoch.
    #[error("future lease epoch {presented} (active fence epoch is {active})")]
    FutureEpoch {
        /// Epoch presented by the caller.
        presented: u64,
        /// Current active epoch.
        active: u64,
    },

    /// Advancing the fence epoch would overflow `u64::MAX`.
    #[error("lease epoch overflow at {current_epoch}")]
    EpochOverflow {
        /// Current epoch at `u64::MAX`.
        current_epoch: u64,
    },

    /// Caller-supplied monotonic clock regressed below the window anchor.
    #[error("monotonic clock regression: now {now_mono_ms} ms < anchor {anchor_mono_ms} ms")]
    MonotonicClockRegression {
        /// Previously recorded monotonic anchor.
        anchor_mono_ms: u64,
        /// Caller-supplied current monotonic clock.
        now_mono_ms: u64,
    },

    /// Local lease window has internally inconsistent deadline metadata.
    #[error("local lease window deadline does not match granted_at + granted_ttl")]
    InvalidLeaseWindow,

    /// Delegated renewal is disabled by policy or grant.
    #[error("delegated renewal is not permitted for this lease")]
    DelegatedRenewalNotAllowed,

    /// Attempted to construct, decode, or verify a renewal delegate claiming capability execution rights.
    #[error("renewal delegate cannot exercise capabilities")]
    DelegateCannotExerciseCapabilities,

    /// Renewal delegation chain was empty.
    #[error("renewal delegation chain cannot be empty")]
    EmptyDelegationChain,

    /// Renewal delegation chain exceeded maximum permitted depth.
    #[error("renewal delegation depth {depth} exceeds maximum {max_depth}")]
    DelegationDepthExceeded {
        /// Attempted delegation depth.
        depth: u8,
        /// Maximum allowed depth.
        max_depth: u8,
    },

    /// Child renewal delegate attempted to widen TTL beyond its parent or lease.
    #[error("renewal delegate attempted to widen `{field}` ({child_ms} ms > {parent_ms} ms)")]
    DelegateWidening {
        /// Field that was widened (`max_renew_ttl_ms` or `delegate_ttl_ms`).
        field: &'static str,
        /// Child value in milliseconds.
        child_ms: u64,
        /// Parent ceiling in milliseconds.
        parent_ms: u64,
    },

    /// Renewal delegate did not match the lease token, pinned delegate, or parent chain link.
    #[error("renewal delegate mismatch: {detail}")]
    DelegateMismatch {
        /// Specific linkage failure detail.
        detail: String,
    },

    /// Renewal delegate's own outer lease window expired.
    #[error("renewal delegate expired at {deadline_mono_ms} ms (now {now_mono_ms} ms)")]
    DelegateExpired {
        /// Monotonic expiry deadline of the delegate.
        deadline_mono_ms: u64,
        /// Current local monotonic clock.
        now_mono_ms: u64,
    },

    /// Per-lease tracked renewal delegate limit ([`MAX_DELEGATES_PER_LEASE`]) was reached.
    #[error("lease already tracks the maximum {max} distinct renewal delegates")]
    TooManyDelegates {
        /// Maximum distinct delegates tracked per lease.
        max: usize,
    },

    /// Cancellation record did not match the target lease token.
    #[error("cancellation record mismatch: {detail}")]
    CancelMismatch {
        /// Specific mismatch detail.
        detail: String,
    },

    /// Renewal or cancellation batch exceeded [`MAX_RENEW_BATCH_SIZE`].
    #[error("batch size {len} exceeds maximum {max}")]
    RenewBatchTooLarge {
        /// Submitted batch length.
        len: usize,
        /// Protocol ceiling.
        max: usize,
    },

    /// A single `RenewBatchRequest` contained duplicate `lease_id` entries.
    #[error("duplicate lease_id {lease_id} in renewal batch")]
    DuplicateLeaseInBatch {
        /// Duplicate lease identifier.
        lease_id: LeaseId,
    },

    /// Lease identifier already exists in [`LeaseMap`].
    #[error("lease {lease_id} already exists in lease map")]
    LeaseAlreadyExists {
        /// Existing lease identifier.
        lease_id: LeaseId,
    },

    /// Lease identifier was not found in [`LeaseMap`].
    #[error("lease {lease_id} not found in lease map")]
    LeaseNotFound {
        /// Unknown lease identifier.
        lease_id: LeaseId,
    },

    /// Lease is not renewable.
    #[error("lease {lease_id} is not renewable")]
    LeaseNotRenewable {
        /// Non-renewable lease identifier.
        lease_id: LeaseId,
    },

    /// Lease has already expired and cannot be renewed or accessed.
    #[error("lease {lease_id} expired at {deadline_mono_ms} ms (now {now_mono_ms} ms)")]
    LeaseExpired {
        /// Expired lease identifier.
        lease_id: LeaseId,
        /// Monotonic expiry deadline.
        deadline_mono_ms: u64,
        /// Current local monotonic clock.
        now_mono_ms: u64,
    },

    /// Lease was explicitly cancelled and cannot be renewed or accessed.
    #[error("lease {lease_id} was cancelled at epoch {final_epoch}")]
    LeaseAlreadyCancelled {
        /// Cancelled lease identifier.
        lease_id: LeaseId,
        /// Final fencing epoch recorded at cancellation.
        final_epoch: u64,
    },

    /// Principal attempting renewal was not authorized (neither holder, issuer, nor valid delegate).
    #[error("principal is not authorized to renew lease {lease_id}")]
    UnauthorizedRenewal {
        /// Target lease identifier.
        lease_id: LeaseId,
    },

    /// Principal attempting cancellation was neither the lease issuer nor holder.
    #[error("principal is not authorized to cancel lease {lease_id}")]
    UnauthorizedCancel {
        /// Target lease identifier.
        lease_id: LeaseId,
    },
}

/// Authority domain governed by a distributed lease (`IDEA-0542`, Track A §4.6).
///
/// Local user ownership and local petnames are deliberately excluded from this
/// enum because they are permanently non-expiring under the local-first
/// invariant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum LeaseDomain {
    /// Passed-in runtime capability or agent delegation (`id-caps`).
    Capability = 1,
    /// Economic pending escrow hold or debit allowance (`id-grants`).
    GrantHold = 2,
    /// Live world presence, input lock, or background `SessionPool` slot.
    WorldSession = 3,
    /// Single-writer or native-spill epoch-fenced write authority (`#2819`).
    WriteEpoch = 4,
    /// Global/upstream namespace registration or directory advertisement.
    NamespaceReg = 5,
}

impl LeaseDomain {
    /// All five lease domains in wire-discriminant order.
    pub const ALL: [Self; 5] = [
        Self::Capability,
        Self::GrantHold,
        Self::WorldSession,
        Self::WriteEpoch,
        Self::NamespaceReg,
    ];

    /// Stable numeric wire discriminant (`1..=5`).
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    /// Decode from a numeric wire discriminant (`1..=5`).
    pub const fn from_u8(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::Capability),
            2 => Some(Self::GrantHold),
            3 => Some(Self::WorldSession),
            4 => Some(Self::WriteEpoch),
            5 => Some(Self::NamespaceReg),
            _ => None,
        }
    }

    /// Stable canonical `snake_case` wire string for this domain.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Capability => "capability",
            Self::GrantHold => "grant_hold",
            Self::WorldSession => "world_session",
            Self::WriteEpoch => "write_epoch",
            Self::NamespaceReg => "namespace_reg",
        }
    }

    /// Parse a canonical `snake_case` wire string fail-closed.
    pub fn parse_str(s: &str) -> Result<Self, LeaseError> {
        match s {
            "capability" => Ok(Self::Capability),
            "grant_hold" => Ok(Self::GrantHold),
            "world_session" => Ok(Self::WorldSession),
            "write_epoch" => Ok(Self::WriteEpoch),
            "namespace_reg" => Ok(Self::NamespaceReg),
            other => Err(LeaseError::UnknownDomain(other.to_owned())),
        }
    }
}

impl fmt::Display for LeaseDomain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// 128-bit non-zero distributed lease identifier.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct LeaseId(pub [u8; 16]);

impl LeaseId {
    /// Byte length of a [`LeaseId`].
    pub const LEN: usize = 16;

    /// Construct a [`LeaseId`] from 16 raw bytes.
    pub const fn new(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    /// Borrow the underlying 16-byte representation.
    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }

    /// Returns `true` if all 16 bytes are zero (forbidden on the wire).
    pub fn is_zero(&self) -> bool {
        self.0 == [0u8; 16]
    }

    /// Validate that this identifier is not all-zero.
    pub fn validate(&self) -> Result<(), LeaseError> {
        if self.is_zero() {
            return Err(LeaseError::ZeroLeaseId);
        }
        Ok(())
    }

    /// Deterministically derive a non-zero domain-separated [`LeaseId`].
    pub fn derive_deterministic(
        issuer_pk: &[u8; 32],
        domain: LeaseDomain,
        resource_id: &str,
        nonce: u64,
    ) -> Self {
        let mut hasher = blake3::Hasher::new();
        hasher.update(LEASE_ID_DERIVE_DOMAIN);
        hasher.update(issuer_pk);
        hasher.update(&[domain.as_u8()]);
        let res_len = u64::try_from(resource_id.len()).unwrap_or(u64::MAX);
        hasher.update(&res_len.to_be_bytes());
        hasher.update(resource_id.as_bytes());
        hasher.update(&nonce.to_be_bytes());
        let digest = hasher.finalize();
        let mut out = [0u8; 16];
        out.copy_from_slice(&digest.as_bytes()[..16]);
        if out == [0u8; 16] {
            out[0] = 1;
        }
        Self(out)
    }

    /// Encode this identifier as 32 lowercase hexadecimal characters.
    pub fn to_hex(&self) -> String {
        let mut out = String::with_capacity(32);
        for byte in self.0 {
            let _ = fmt::Write::write_fmt(&mut out, format_args!("{byte:02x}"));
        }
        out
    }
}

impl fmt::Debug for LeaseId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "LeaseId({})", self.to_hex())
    }
}

impl fmt::Display for LeaseId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

/// Compute a deterministic, domain-separated, length-framed BLAKE3 digest over
/// a lease's `(domain, resource_id, scope_id, scope_payload)` binding.
pub fn scope_digest_for(
    domain: LeaseDomain,
    resource_id: &str,
    scope_id: &str,
    scope_payload: &[u8],
) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(LEASE_SCOPE_DIGEST_DOMAIN);
    hasher.update(&[domain.as_u8()]);
    let rlen = u64::try_from(resource_id.len()).unwrap_or(u64::MAX);
    hasher.update(&rlen.to_be_bytes());
    hasher.update(resource_id.as_bytes());
    let slen = u64::try_from(scope_id.len()).unwrap_or(u64::MAX);
    hasher.update(&slen.to_be_bytes());
    hasher.update(scope_id.as_bytes());
    let plen = u64::try_from(scope_payload.len()).unwrap_or(u64::MAX);
    hasher.update(&plen.to_be_bytes());
    hasher.update(scope_payload);
    *hasher.finalize().as_bytes()
}

/// Local monotonic lease deadline tracker (`Lease.ABSOLUTE` local-only).
///
/// Anchors a wire-relative `granted_ttl_ms` against a caller-supplied monotonic
/// millisecond clock (`now_mono_ms`), preserving complete immunity to peer
/// wall-clock skew. Half-open active interval: `[granted_at_mono_ms, deadline_mono_ms)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalLeaseWindow {
    /// Caller-supplied local monotonic timestamp (ms) when anchored.
    pub granted_at_mono_ms: u64,
    /// Relative duration granted on the wire (`> 0`).
    pub granted_ttl_ms: u64,
    /// Saturating monotonic expiry deadline (`granted_at_mono_ms.saturating_add(granted_ttl_ms)`).
    pub deadline_mono_ms: u64,
}

impl LocalLeaseWindow {
    /// Anchor a positive relative TTL at `granted_at_mono_ms`.
    pub const fn new(granted_at_mono_ms: u64, granted_ttl_ms: u64) -> Result<Self, LeaseError> {
        if granted_ttl_ms == 0 {
            return Err(LeaseError::ZeroTtl);
        }
        Ok(Self {
            granted_at_mono_ms,
            granted_ttl_ms,
            deadline_mono_ms: granted_at_mono_ms.saturating_add(granted_ttl_ms),
        })
    }

    /// Anchor a verified [`LeaseToken`]'s relative duration at `now_mono_ms`.
    pub const fn from_token(token: &LeaseToken, now_mono_ms: u64) -> Result<Self, LeaseError> {
        Self::new(now_mono_ms, token.grant.granted_ttl_ms)
    }

    /// Verify internal consistency (`granted_ttl_ms > 0` and exact saturating deadline).
    pub const fn validate(&self) -> Result<(), LeaseError> {
        if self.granted_ttl_ms == 0 {
            return Err(LeaseError::ZeroTtl);
        }
        if self.deadline_mono_ms != self.granted_at_mono_ms.saturating_add(self.granted_ttl_ms) {
            return Err(LeaseError::InvalidLeaseWindow);
        }
        Ok(())
    }

    /// Monotonic timestamp (ms) at which this window was anchored.
    pub const fn granted_at_mono_ms(&self) -> u64 {
        self.granted_at_mono_ms
    }

    /// Relative wire duration (ms) anchored by this window.
    pub const fn granted_ttl_ms(&self) -> u64 {
        self.granted_ttl_ms
    }

    /// Saturating monotonic expiry deadline (ms).
    pub const fn deadline_mono_ms(&self) -> u64 {
        self.deadline_mono_ms
    }

    /// Returns `true` when `now_mono_ms` has reached or passed `deadline_mono_ms`.
    pub const fn is_expired(&self, now_mono_ms: u64) -> bool {
        now_mono_ms >= self.deadline_mono_ms
    }

    /// Returns `true` iff `now_mono_ms` lies strictly inside `[granted_at_mono_ms, deadline_mono_ms)`.
    pub const fn is_active_at(&self, now_mono_ms: u64) -> bool {
        now_mono_ms >= self.granted_at_mono_ms && now_mono_ms < self.deadline_mono_ms
    }

    /// Remaining lifetime in milliseconds at `now_mono_ms`, clamped to `<= granted_ttl_ms`.
    pub const fn remaining_ms(&self, now_mono_ms: u64) -> u64 {
        if now_mono_ms >= self.deadline_mono_ms {
            0
        } else {
            let remaining = self.deadline_mono_ms.saturating_sub(now_mono_ms);
            if remaining > self.granted_ttl_ms {
                self.granted_ttl_ms
            } else {
                remaining
            }
        }
    }

    /// Returns `true` when the lease is expired or within `margin_ms` of expiry.
    ///
    /// Overflow-safe for all `margin_ms` up to `u64::MAX`.
    pub const fn needs_renewal(&self, now_mono_ms: u64, margin_ms: u64) -> bool {
        self.is_expired(now_mono_ms) || self.remaining_ms(now_mono_ms) <= margin_ms
    }

    /// Produce a fresh renewed window at `now_mono_ms`, rejecting monotonic clock regression.
    pub const fn renew_window(
        &self,
        new_granted_ttl_ms: u64,
        now_mono_ms: u64,
    ) -> Result<Self, LeaseError> {
        if now_mono_ms < self.granted_at_mono_ms {
            return Err(LeaseError::MonotonicClockRegression {
                anchor_mono_ms: self.granted_at_mono_ms,
                now_mono_ms,
            });
        }
        Self::new(now_mono_ms, new_granted_ttl_ms)
    }
}

/// Monotonic fencing-epoch tracker rejecting delayed old-epoch operations.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(deny_unknown_fields)]
pub struct LeaseFence {
    active_epoch: u64,
}

impl LeaseFence {
    /// Create a fence initialized at `initial_epoch` (`0` before any grant).
    pub const fn new(initial_epoch: u64) -> Self {
        Self {
            active_epoch: initial_epoch,
        }
    }

    /// Current highest active epoch.
    pub const fn active_epoch(&self) -> u64 {
        self.active_epoch
    }

    /// Compute the next monotonic epoch without mutating the fence.
    pub const fn peek_next_epoch(&self) -> Result<u64, LeaseError> {
        match self.active_epoch.checked_add(1) {
            Some(next) => Ok(next),
            None => Err(LeaseError::EpochOverflow {
                current_epoch: self.active_epoch,
            }),
        }
    }

    /// Increment and return the next monotonic epoch, failing closed at `u64::MAX`.
    pub fn next_epoch(&mut self) -> Result<u64, LeaseError> {
        let next = self.peek_next_epoch()?;
        self.active_epoch = next;
        Ok(next)
    }

    /// Check that `presented_epoch` is non-zero and not older than `active_epoch`.
    pub const fn check_epoch(&self, presented_epoch: u64) -> Result<(), LeaseError> {
        if presented_epoch == 0 {
            return Err(LeaseError::InvalidEpoch);
        }
        if presented_epoch < self.active_epoch {
            return Err(LeaseError::StaleEpoch {
                presented: presented_epoch,
                active: self.active_epoch,
            });
        }
        Ok(())
    }

    /// Check that `presented_epoch` is non-zero and equals `active_epoch` exactly.
    pub const fn check_exact(&self, presented_epoch: u64) -> Result<(), LeaseError> {
        if presented_epoch == 0 {
            return Err(LeaseError::InvalidEpoch);
        }
        if presented_epoch < self.active_epoch {
            return Err(LeaseError::StaleEpoch {
                presented: presented_epoch,
                active: self.active_epoch,
            });
        }
        if presented_epoch > self.active_epoch {
            return Err(LeaseError::FutureEpoch {
                presented: presented_epoch,
                active: self.active_epoch,
            });
        }
        Ok(())
    }

    /// Advance the fence strictly forward to `new_epoch`.
    pub const fn advance_to(&mut self, new_epoch: u64) -> Result<(), LeaseError> {
        if new_epoch == 0 {
            return Err(LeaseError::InvalidEpoch);
        }
        if new_epoch <= self.active_epoch {
            return Err(LeaseError::StaleEpoch {
                presented: new_epoch,
                active: self.active_epoch,
            });
        }
        self.active_epoch = new_epoch;
        Ok(())
    }

    /// Storage-side monotonic ratchet: reject `0` or stale epochs, and advance
    /// when `presented_epoch > active_epoch`.
    pub fn verify_and_accept(&mut self, presented_epoch: u64) -> Result<(), LeaseError> {
        self.check_epoch(presented_epoch)?;
        if presented_epoch > self.active_epoch {
            self.active_epoch = presented_epoch;
        }
        Ok(())
    }

    /// Check a [`LeaseToken`]'s epoch against this fence.
    pub const fn check_token(&self, token: &LeaseToken) -> Result<(), LeaseError> {
        self.check_epoch(token.grant.epoch)
    }
}

/// Wire-safe single-round lease request (`LE.2.1`, zero wall-clock timestamps).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeaseRequest {
    /// Proposed non-zero 128-bit lease identifier.
    pub lease_id: LeaseId,
    /// Authority domain requested.
    pub domain: LeaseDomain,
    /// Bounded identifier of the target resource (`1..=256` bytes).
    pub resource_id: String,
    /// Bounded identifier of the logical scope (`1..=256` bytes).
    pub scope_id: String,
    /// 32-byte BLAKE3 scope commitment digest.
    pub scope_digest: [u8; 32],
    /// Ed25519 verifying key of the prospective lease holder.
    pub holder_pk: [u8; 32],
    /// Desired relative duration in ms (`> 0`; `u64::MAX` represents Jini `Lease.ANY`).
    pub requested_ttl_ms: u64,
    /// Whether the holder requests renewal eligibility.
    pub renewable: bool,
    /// Optional pinned Ed25519 verifying key for a delegated renewal relay (`LE.3.2`).
    pub renewer_delegate_pk: Option<[u8; 32]>,
}

/// Grantor policy controlling single-round TTL clamping, RTT safety margin,
/// and renewal eligibility.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeaseNegotiationPolicy {
    /// Maximum granted TTL in milliseconds (`1..=MAX_LEASE_TTL_MS`).
    pub max_ttl_ms: u64,
    /// Maximum per-renewal TTL in milliseconds (`0` disables renewal).
    pub max_renew_ttl_ms: u64,
    /// Whether leases issued under this policy may be renewed.
    pub allow_renewal: bool,
    /// Whether third-party [`LeaseRenewalDelegate`] relays are permitted.
    pub allow_delegated_renewal: bool,
    /// Optional RTT safety margin subtracted from clamped TTLs before granting.
    pub rtt_safety_margin_ms: u64,
}

impl LeaseNegotiationPolicy {
    /// Construct a permissive single-ceiling policy with zero RTT safety margin.
    pub const fn simple(max_ttl_ms: u64) -> Self {
        Self {
            max_ttl_ms,
            max_renew_ttl_ms: max_ttl_ms,
            allow_renewal: true,
            allow_delegated_renewal: true,
            rtt_safety_margin_ms: 0,
        }
    }

    /// Validate that the policy bounds are well-formed.
    pub const fn validate(&self) -> Result<(), LeaseError> {
        if self.max_ttl_ms == 0 {
            return Err(LeaseError::ZeroMaxTtl);
        }
        if self.max_ttl_ms > MAX_LEASE_TTL_MS {
            return Err(LeaseError::TtlExceedsProtocolLimit {
                ttl_ms: self.max_ttl_ms,
                max_ms: MAX_LEASE_TTL_MS,
            });
        }
        if self.max_renew_ttl_ms > MAX_LEASE_TTL_MS {
            return Err(LeaseError::TtlExceedsProtocolLimit {
                ttl_ms: self.max_renew_ttl_ms,
                max_ms: MAX_LEASE_TTL_MS,
            });
        }
        Ok(())
    }
}

/// Allowed CBOR keys for [`LeaseGrant`] (strictly closed; zero wall-clock keys).
const LEASE_GRANT_KEYS: &[&str] = &[
    "v",
    "lease_id",
    "domain",
    "resource_id",
    "scope_id",
    "scope_digest",
    "issuer_pk",
    "holder_pk",
    "epoch",
    "granted_ttl_ms",
    "renewable",
    "max_renew_ttl_ms",
    "renewer_delegate_pk",
];

/// Unsigned canonical wire payload of a granted distributed lease (zero wall-clock timestamps).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeaseGrant {
    /// Wire format version; must equal [`LEASE_WIRE_VERSION`].
    pub version: u64,
    /// Non-zero 128-bit lease identifier.
    pub lease_id: LeaseId,
    /// Lease authority domain.
    pub domain: LeaseDomain,
    /// Target resource identifier (`1..=256` bytes).
    pub resource_id: String,
    /// Logical scope identifier (`1..=256` bytes).
    pub scope_id: String,
    /// 32-byte BLAKE3 commitment to the bound scope payload.
    pub scope_digest: [u8; 32],
    /// Grantor Ed25519 verifying key.
    pub issuer_pk: [u8; 32],
    /// Holder Ed25519 verifying key.
    pub holder_pk: [u8; 32],
    /// Monotonic fencing epoch (`>= 1`).
    pub epoch: u64,
    /// Relative granted TTL in milliseconds (`1..=MAX_LEASE_TTL_MS`).
    pub granted_ttl_ms: u64,
    /// Whether this lease may be renewed.
    pub renewable: bool,
    /// Maximum TTL permitted per renewal (`0` iff `!renewable`).
    pub max_renew_ttl_ms: u64,
    /// Optional pinned renewal-only delegate public key (`None` required iff `!renewable`).
    pub renewer_delegate_pk: Option<[u8; 32]>,
}

impl LeaseGrant {
    /// Validate all intrinsic invariants of this grant fail-closed.
    pub fn validate(&self) -> Result<(), LeaseError> {
        if self.version != LEASE_WIRE_VERSION {
            return Err(LeaseError::UnsupportedVersion {
                found: self.version,
            });
        }
        self.lease_id.validate()?;
        check_bounded_label(&self.resource_id, "resource_id", MAX_RESOURCE_ID_BYTES)?;
        check_bounded_label(&self.scope_id, "scope_id", MAX_SCOPE_ID_BYTES)?;
        let _ = verify_lease_public_key(&self.issuer_pk, "issuer_pk")?;
        let _ = verify_lease_public_key(&self.holder_pk, "holder_pk")?;
        if self.epoch == 0 {
            return Err(LeaseError::InvalidEpoch);
        }
        if self.granted_ttl_ms == 0 {
            return Err(LeaseError::ZeroTtl);
        }
        if self.granted_ttl_ms > MAX_LEASE_TTL_MS {
            return Err(LeaseError::TtlExceedsProtocolLimit {
                ttl_ms: self.granted_ttl_ms,
                max_ms: MAX_LEASE_TTL_MS,
            });
        }
        if self.renewable {
            if self.max_renew_ttl_ms == 0 {
                return Err(LeaseError::InconsistentRenewability);
            }
            if self.max_renew_ttl_ms > MAX_LEASE_TTL_MS {
                return Err(LeaseError::TtlExceedsProtocolLimit {
                    ttl_ms: self.max_renew_ttl_ms,
                    max_ms: MAX_LEASE_TTL_MS,
                });
            }
            if let Some(dpk) = &self.renewer_delegate_pk {
                let _ = verify_lease_public_key(dpk, "renewer_delegate_pk")?;
            }
        } else if self.max_renew_ttl_ms != 0 || self.renewer_delegate_pk.is_some() {
            return Err(LeaseError::InconsistentRenewability);
        }
        Ok(())
    }

    pub(crate) fn to_cbor_value(&self) -> Value {
        let mut entries = vec![
            ("v", Value::UInt(self.version)),
            ("lease_id", Value::Bytes(self.lease_id.0.to_vec())),
            ("domain", Value::Text(self.domain.as_str().to_owned())),
            ("resource_id", Value::Text(self.resource_id.clone())),
            ("scope_id", Value::Text(self.scope_id.clone())),
            ("scope_digest", Value::Bytes(self.scope_digest.to_vec())),
            ("issuer_pk", Value::Bytes(self.issuer_pk.to_vec())),
            ("holder_pk", Value::Bytes(self.holder_pk.to_vec())),
            ("epoch", Value::UInt(self.epoch)),
            ("granted_ttl_ms", Value::UInt(self.granted_ttl_ms)),
            ("renewable", Value::Bool(self.renewable)),
            ("max_renew_ttl_ms", Value::UInt(self.max_renew_ttl_ms)),
        ];
        if let Some(dpk) = &self.renewer_delegate_pk {
            entries.push(("renewer_delegate_pk", Value::Bytes(dpk.to_vec())));
        }
        cbor_map(entries)
    }

    pub(crate) fn from_cbor_value(value: Value) -> Result<Self, LeaseError> {
        let mut fields = CborFields::from_value(value, LEASE_GRANT_KEYS)?;
        let version = fields.req_u64("v")?;
        let lease_id = LeaseId(fields.req_bytes::<16>("lease_id")?);
        let domain_str = fields.req_text("domain")?;
        let domain = LeaseDomain::parse_str(&domain_str)?;
        let resource_id = fields.req_text("resource_id")?;
        let scope_id = fields.req_text("scope_id")?;
        let scope_digest = fields.req_bytes::<32>("scope_digest")?;
        let issuer_pk = fields.req_bytes::<32>("issuer_pk")?;
        let holder_pk = fields.req_bytes::<32>("holder_pk")?;
        let epoch = fields.req_u64("epoch")?;
        let granted_ttl_ms = fields.req_u64("granted_ttl_ms")?;
        let renewable = fields.req_bool("renewable")?;
        let max_renew_ttl_ms = fields.req_u64("max_renew_ttl_ms")?;
        let renewer_delegate_pk = fields.opt_bytes::<32>("renewer_delegate_pk")?;
        fields.finish()?;

        let grant = Self {
            version,
            lease_id,
            domain,
            resource_id,
            scope_id,
            scope_digest,
            issuer_pk,
            holder_pk,
            epoch,
            granted_ttl_ms,
            renewable,
            max_renew_ttl_ms,
            renewer_delegate_pk,
        };
        grant.validate()?;
        Ok(grant)
    }

    /// Encode this grant in canonical CBOR after validating all invariants.
    pub fn to_canonical_cbor(&self) -> Result<Vec<u8>, LeaseError> {
        self.validate()?;
        let mut entries = vec![
            ("v", Value::UInt(self.version)),
            ("lease_id", Value::Bytes(self.lease_id.0.to_vec())),
            ("domain", Value::Text(self.domain.as_str().to_owned())),
            ("resource_id", Value::Text(self.resource_id.clone())),
            ("scope_id", Value::Text(self.scope_id.clone())),
            ("scope_digest", Value::Bytes(self.scope_digest.to_vec())),
            ("issuer_pk", Value::Bytes(self.issuer_pk.to_vec())),
            ("holder_pk", Value::Bytes(self.holder_pk.to_vec())),
            ("epoch", Value::UInt(self.epoch)),
            ("granted_ttl_ms", Value::UInt(self.granted_ttl_ms)),
            ("renewable", Value::Bool(self.renewable)),
            ("max_renew_ttl_ms", Value::UInt(self.max_renew_ttl_ms)),
        ];
        if let Some(dpk) = &self.renewer_delegate_pk {
            entries.push(("renewer_delegate_pk", Value::Bytes(dpk.to_vec())));
        }
        encode_cbor_map(entries)
    }

    /// Strictly decode and validate a canonical CBOR [`LeaseGrant`].
    pub fn decode_canonical(bytes: &[u8]) -> Result<Self, LeaseError> {
        let value = crate::canonical_cbor::decode_canonical(bytes).map_err(LeaseError::Cbor)?;
        Self::from_cbor_value(value)
    }
}

/// Perform single-round lease negotiation at an explicit positive `epoch`.
pub fn negotiate_lease_at_epoch(
    request: &LeaseRequest,
    issuer_pk: [u8; 32],
    epoch: u64,
    policy: LeaseNegotiationPolicy,
) -> Result<LeaseGrant, LeaseError> {
    if epoch == 0 {
        return Err(LeaseError::InvalidEpoch);
    }
    request.lease_id.validate()?;
    check_bounded_label(&request.resource_id, "resource_id", MAX_RESOURCE_ID_BYTES)?;
    check_bounded_label(&request.scope_id, "scope_id", MAX_SCOPE_ID_BYTES)?;
    let _ = verify_lease_public_key(&issuer_pk, "issuer_pk")?;
    let _ = verify_lease_public_key(&request.holder_pk, "holder_pk")?;
    policy.validate()?;
    if request.requested_ttl_ms == 0 {
        return Err(LeaseError::ZeroTtl);
    }

    let clamped = request.requested_ttl_ms.min(policy.max_ttl_ms);
    let granted_ttl_ms = clamped
        .checked_sub(policy.rtt_safety_margin_ms)
        .filter(|&ttl| ttl > 0)
        .ok_or(LeaseError::TtlExhaustedByRttMargin {
            clamped_ttl_ms: clamped,
            rtt_safety_margin_ms: policy.rtt_safety_margin_ms,
        })?;

    let renewable = request.renewable && policy.allow_renewal && policy.max_renew_ttl_ms > 0;
    if let Some(dpk) = &request.renewer_delegate_pk {
        if !renewable || !policy.allow_delegated_renewal {
            return Err(LeaseError::DelegatedRenewalNotAllowed);
        }
        let _ = verify_lease_public_key(dpk, "renewer_delegate_pk")?;
    }

    let max_renew_ttl_ms = if renewable {
        policy.max_renew_ttl_ms.min(policy.max_ttl_ms)
    } else {
        0
    };

    let grant = LeaseGrant {
        version: LEASE_WIRE_VERSION,
        lease_id: request.lease_id,
        domain: request.domain,
        resource_id: request.resource_id.clone(),
        scope_id: request.scope_id.clone(),
        scope_digest: request.scope_digest,
        issuer_pk,
        holder_pk: request.holder_pk,
        epoch,
        granted_ttl_ms,
        renewable,
        max_renew_ttl_ms,
        renewer_delegate_pk: request.renewer_delegate_pk,
    };
    grant.validate()?;
    Ok(grant)
}

/// Perform atomic single-round lease negotiation against `fence`.
///
/// Validates every request, key, policy, and epoch invariant BEFORE mutating
/// `fence`: on any error, `fence.active_epoch()` remains completely unchanged.
pub fn negotiate_lease(
    request: &LeaseRequest,
    issuer_pk: [u8; 32],
    fence: &mut LeaseFence,
    policy: LeaseNegotiationPolicy,
) -> Result<LeaseGrant, LeaseError> {
    let next_epoch = fence.peek_next_epoch()?;
    let grant = negotiate_lease_at_epoch(request, issuer_pk, next_epoch, policy)?;
    fence.advance_to(next_epoch)?;
    Ok(grant)
}

/// Validate a 32-byte Ed25519 public key strictly, rejecting invalid/non-canonical
/// curve encodings, all 8 small-order torsion points, and mixed-order points.
///
/// Shared across `id-core::jini_lease` and downstream `id-caps` modules (`lease_policy`,
/// `quota_cap`) without adding external dependencies to `id-caps`.
pub fn verify_lease_public_key(
    bytes: &[u8; 32],
    field: &'static str,
) -> Result<VerifyingKey, LeaseError> {
    validate_ed25519_public_key(bytes, field).map_err(|err| match err {
        JournalError::WeakKey { field } => LeaseError::WeakKey { field },
        _ => LeaseError::InvalidPublicKey { field },
    })
}

/// Strictly verify an Ed25519 signature over `preimage`, enforcing:
/// 1. Prime-order, torsion-free, canonical public key ([`verify_lease_public_key`]);
/// 2. Canonical `s < L` scalar encoding;
/// 3. Canonical, non-small-order, torsion-free `R` point encoding;
/// 4. Strict verification via [`VerifyingKey::verify_strict`].
pub fn verify_ed25519_strict(
    public_key: &[u8; 32],
    key_field: &'static str,
    preimage: &[u8],
    signature: &[u8; 64],
) -> Result<(), LeaseError> {
    let vk = verify_lease_public_key(public_key, key_field)?;

    let mut r_bytes = [0u8; 32];
    r_bytes.copy_from_slice(&signature[..32]);
    let mut s_bytes = [0u8; 32];
    s_bytes.copy_from_slice(&signature[32..]);

    if Option::<Scalar>::from(Scalar::from_canonical_bytes(s_bytes)).is_none() {
        return Err(LeaseError::InvalidSignature);
    }
    let Some(r_point) = CompressedEdwardsY(r_bytes).decompress() else {
        return Err(LeaseError::InvalidSignature);
    };
    if r_point.compress().to_bytes() != r_bytes
        || r_point.is_small_order()
        || !r_point.is_torsion_free()
    {
        return Err(LeaseError::InvalidSignature);
    }

    vk.verify_strict(preimage, &Signature::from_bytes(signature))
        .map_err(|_err| LeaseError::InvalidSignature)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod serde_hardening_tests {
    use super::*;

    #[test]
    fn lease_core_wire_types_reject_unknown_fields() {
        let win = LocalLeaseWindow::new(1_000, 5_000).unwrap();
        let mut win_val = serde_json::to_value(win).unwrap();
        assert_eq!(
            serde_json::from_value::<LocalLeaseWindow>(win_val.clone()).unwrap(),
            win
        );
        win_val
            .as_object_mut()
            .unwrap()
            .insert("wall_clock".to_owned(), serde_json::json!(999));
        assert!(serde_json::from_value::<LocalLeaseWindow>(win_val).is_err());

        let policy = LeaseNegotiationPolicy {
            max_ttl_ms: 60_000,
            max_renew_ttl_ms: 30_000,
            allow_renewal: true,
            allow_delegated_renewal: true,
            rtt_safety_margin_ms: 500,
        };
        let mut pol_val = serde_json::to_value(policy).unwrap();
        assert_eq!(
            serde_json::from_value::<LeaseNegotiationPolicy>(pol_val.clone()).unwrap(),
            policy
        );
        pol_val
            .as_object_mut()
            .unwrap()
            .insert("bypass_cap".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<LeaseNegotiationPolicy>(pol_val).is_err());

        let req = LeaseRequest {
            lease_id: LeaseId::new([1; 16]),
            domain: LeaseDomain::Capability,
            resource_id: "res-1".to_owned(),
            scope_id: "scope-1".to_owned(),
            scope_digest: [2; 32],
            holder_pk: [3; 32],
            requested_ttl_ms: 10_000,
            renewable: true,
            renewer_delegate_pk: None,
        };
        let mut req_val = serde_json::to_value(&req).unwrap();
        assert_eq!(
            serde_json::from_value::<LeaseRequest>(req_val.clone()).unwrap(),
            req
        );
        req_val
            .as_object_mut()
            .unwrap()
            .insert("smuggled".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<LeaseRequest>(req_val).is_err());

        let grant = LeaseGrant {
            version: LEASE_WIRE_VERSION,
            lease_id: LeaseId::new([1; 16]),
            domain: LeaseDomain::Capability,
            resource_id: "res-1".to_owned(),
            scope_id: "scope-1".to_owned(),
            scope_digest: [2; 32],
            issuer_pk: [4; 32],
            holder_pk: [3; 32],
            epoch: 1,
            granted_ttl_ms: 10_000,
            renewable: true,
            max_renew_ttl_ms: 10_000,
            renewer_delegate_pk: None,
        };
        let mut grant_val = serde_json::to_value(&grant).unwrap();
        assert_eq!(
            serde_json::from_value::<LeaseGrant>(grant_val.clone()).unwrap(),
            grant
        );
        grant_val
            .as_object_mut()
            .unwrap()
            .insert("extra_scope".to_owned(), serde_json::json!("*"));
        assert!(serde_json::from_value::<LeaseGrant>(grant_val).is_err());
    }

    #[test]
    fn lease_fence_rejects_unknown_fields() {
        let fence = LeaseFence::new(7);
        let mut fence_val = serde_json::to_value(fence).unwrap();
        assert_eq!(
            serde_json::from_value::<LeaseFence>(fence_val.clone()).unwrap(),
            fence
        );
        fence_val
            .as_object_mut()
            .unwrap()
            .insert("bypass_fence".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<LeaseFence>(fence_val).is_err());
    }
}
