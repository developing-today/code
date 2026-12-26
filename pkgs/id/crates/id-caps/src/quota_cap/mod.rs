//! Six-vector attenuatable and Jini-leased `QuotaCap` capability tokens with
//! exact Dominant Resource Fairness (`DrfScheduler`) scheduling
//! (`IDEA-0639`, Track I §4.3, `#15577`).
//!
//! ## Six-Vector Resource Model
//!
//! [`ResourceVector`] captures six orthogonal resource ceilings (`u64`):
//! - `compute_fuel`: Wasmtime instruction fuel units (Track I conceptual `cpu_fuel_per_sec`, `IDEA-0046`)
//! - `memory_bytes`: resident / logical memory ceiling in bytes (`memory_bytes_peak`, `#557`)
//! - `storage_bytes`: durable graph + blob + snapshot storage ceiling in bytes (`storage_bytes_total`)
//! - `ingress_bandwidth_bps`: inbound append / network ingress rate in bytes/sec (`journal_ops_per_sec`)
//! - `egress_bandwidth_bps`: outbound blob / network egress rate in bytes/sec (`blob_egress_bytes_per_sec`)
//! - `concurrent_slots`: concurrent execution / query / session slots (`query_rows_per_sec`)
//!
//! ## Zero Floating-Point & Zero Ambient Clock Invariants
//!
//! - **Zero floats (`f32`/`f64`):** [`ExactShare`] represents shares as
//!   canonical GCD-reduced rationals `(numerator, denominator)` with total
//!   ordering via exact `u128` cross-multiplication (`(2^64 - 1)^2 < u128::MAX`).
//! - **Zero ambient clocks:** All expiry checks consume caller-supplied
//!   `now_mono_ms: u64` anchored against [`id_core::jini_lease::LocalLeaseWindow`]
//!   and enforce the effective leaf deadline
//!   `min(window.deadline, window.granted_at + leaf.granted_ttl_ms)`.
//! - **Strict Cryptography & Canonical CBOR:** [`QuotaCapToken`] uses
//!   [`id_core::canonical_cbor`] closed maps and
//!   [`id_core::jini_lease::verify_lease_public_key`] / [`id_core::jini_lease::verify_ed25519_strict`].

mod drf;
mod token;

use std::cmp::Ordering;
use std::fmt;

use id_core::canonical_cbor::CborError;
use id_core::jini_lease::{LeaseError, LeaseId};
use serde::{Deserialize, Serialize};

use crate::account_quota::{
    AccountQuotas, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES,
    DEFAULT_ACCOUNT_MAX_WORLDS,
};
use crate::world_limits::DEFAULT_WORLD_TOTAL_MEMORY_BYTES;

pub use drf::{AllocationGrant, DrfScheduler, ReclaimReason, ReclaimedTenant};
pub use token::{
    MAX_QUOTA_CHAIN_DEPTH, MAX_QUOTA_SCOPE_BYTES, MAX_QUOTA_TOKEN_ID_BYTES,
    QUOTA_CAP_DIGEST_DOMAIN, QUOTA_CAP_SIGNING_DOMAIN, QUOTA_CAP_VERSION, QuotaCapToken,
    is_valid_subscope, verify_chain,
};

/// Number of orthogonal dimensions in [`ResourceVector`].
pub const RESOURCE_VECTOR_DIMS: usize = 6;

/// Safe default laptop inbound bandwidth ceiling (16 MiB/s).
pub const DEFAULT_LAPTOP_INGRESS_BPS: u64 = 16 * 1024 * 1024;

/// Safe default laptop outbound bandwidth ceiling (16 MiB/s).
pub const DEFAULT_LAPTOP_EGRESS_BPS: u64 = 16 * 1024 * 1024;

/// Orthogonal resource dimensions governed by [`ResourceVector`] and [`DrfScheduler`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResourceDimension {
    /// Wasmtime compute instruction fuel units.
    ComputeFuel,
    /// Resident / logical memory ceiling in bytes.
    MemoryBytes,
    /// Durable storage ceiling in bytes.
    StorageBytes,
    /// Inbound bandwidth / append ingress rate in bytes/sec.
    IngressBandwidthBps,
    /// Outbound network / blob egress rate in bytes/sec.
    EgressBandwidthBps,
    /// Concurrent execution / query / session slots.
    ConcurrentSlots,
}

impl ResourceDimension {
    /// All six resource dimensions in canonical order.
    pub const ALL: [Self; RESOURCE_VECTOR_DIMS] = [
        Self::ComputeFuel,
        Self::MemoryBytes,
        Self::StorageBytes,
        Self::IngressBandwidthBps,
        Self::EgressBandwidthBps,
        Self::ConcurrentSlots,
    ];

    /// Stable canonical `snake_case` wire string for this dimension.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ComputeFuel => "compute_fuel",
            Self::MemoryBytes => "memory_bytes",
            Self::StorageBytes => "storage_bytes",
            Self::IngressBandwidthBps => "ingress_bandwidth_bps",
            Self::EgressBandwidthBps => "egress_bandwidth_bps",
            Self::ConcurrentSlots => "concurrent_slots",
        }
    }
}

impl fmt::Display for ResourceDimension {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Six-vector resource ceiling, demand, or allocation (`u64` per dimension, zero floats).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceVector {
    /// Compute fuel budget (Wasmtime instruction fuel units; `IDEA-0046`).
    pub compute_fuel: u64,
    /// Resident / logical memory ceiling in bytes (`#557`).
    pub memory_bytes: u64,
    /// Durable storage ceiling in bytes (graph + blobs + snapshots).
    pub storage_bytes: u64,
    /// Inbound bandwidth / append ingress rate in bytes per second.
    pub ingress_bandwidth_bps: u64,
    /// Outbound network / blob egress rate in bytes per second.
    pub egress_bandwidth_bps: u64,
    /// Concurrent execution / query / session slots.
    pub concurrent_slots: u64,
}

impl ResourceVector {
    /// All-zero six-vector.
    pub const ZERO: Self = Self {
        compute_fuel: 0,
        memory_bytes: 0,
        storage_bytes: 0,
        ingress_bandwidth_bps: 0,
        egress_bandwidth_bps: 0,
        concurrent_slots: 0,
    };

    /// Safe default laptop ceiling matching `account_quota` and `world_limits` defaults.
    pub const fn laptop_default() -> Self {
        Self {
            compute_fuel: DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND,
            memory_bytes: DEFAULT_WORLD_TOTAL_MEMORY_BYTES,
            storage_bytes: DEFAULT_ACCOUNT_MAX_STORAGE_BYTES,
            ingress_bandwidth_bps: DEFAULT_LAPTOP_INGRESS_BPS,
            egress_bandwidth_bps: DEFAULT_LAPTOP_EGRESS_BPS,
            concurrent_slots: DEFAULT_ACCOUNT_MAX_WORLDS as u64,
        }
    }

    /// Additive bridge lifting an [`AccountQuotas`] struct into a six-vector ceiling.
    pub const fn from_account_quotas(
        quotas: &AccountQuotas,
        memory_bytes: u64,
        ingress_bandwidth_bps: u64,
        egress_bandwidth_bps: u64,
    ) -> Self {
        Self {
            compute_fuel: quotas.max_fuel_per_second,
            memory_bytes,
            storage_bytes: quotas.max_storage_bytes,
            ingress_bandwidth_bps,
            egress_bandwidth_bps,
            concurrent_slots: quotas.max_worlds as u64,
        }
    }

    /// Convert to a fixed 6-element array in [`ResourceDimension::ALL`] order.
    pub const fn as_array(&self) -> [u64; RESOURCE_VECTOR_DIMS] {
        [
            self.compute_fuel,
            self.memory_bytes,
            self.storage_bytes,
            self.ingress_bandwidth_bps,
            self.egress_bandwidth_bps,
            self.concurrent_slots,
        ]
    }

    /// Construct from a fixed 6-element array in [`ResourceDimension::ALL`] order.
    pub const fn from_array(v: [u64; RESOURCE_VECTOR_DIMS]) -> Self {
        Self {
            compute_fuel: v[0],
            memory_bytes: v[1],
            storage_bytes: v[2],
            ingress_bandwidth_bps: v[3],
            egress_bandwidth_bps: v[4],
            concurrent_slots: v[5],
        }
    }

    /// Read one resource dimension value.
    pub const fn get(&self, dim: ResourceDimension) -> u64 {
        match dim {
            ResourceDimension::ComputeFuel => self.compute_fuel,
            ResourceDimension::MemoryBytes => self.memory_bytes,
            ResourceDimension::StorageBytes => self.storage_bytes,
            ResourceDimension::IngressBandwidthBps => self.ingress_bandwidth_bps,
            ResourceDimension::EgressBandwidthBps => self.egress_bandwidth_bps,
            ResourceDimension::ConcurrentSlots => self.concurrent_slots,
        }
    }

    /// Overflow-checked component-wise addition.
    pub const fn checked_add(self, rhs: Self) -> Option<Self> {
        let Some(compute_fuel) = self.compute_fuel.checked_add(rhs.compute_fuel) else {
            return None;
        };
        let Some(memory_bytes) = self.memory_bytes.checked_add(rhs.memory_bytes) else {
            return None;
        };
        let Some(storage_bytes) = self.storage_bytes.checked_add(rhs.storage_bytes) else {
            return None;
        };
        let Some(ingress_bandwidth_bps) = self
            .ingress_bandwidth_bps
            .checked_add(rhs.ingress_bandwidth_bps)
        else {
            return None;
        };
        let Some(egress_bandwidth_bps) = self
            .egress_bandwidth_bps
            .checked_add(rhs.egress_bandwidth_bps)
        else {
            return None;
        };
        let Some(concurrent_slots) = self.concurrent_slots.checked_add(rhs.concurrent_slots) else {
            return None;
        };
        Some(Self {
            compute_fuel,
            memory_bytes,
            storage_bytes,
            ingress_bandwidth_bps,
            egress_bandwidth_bps,
            concurrent_slots,
        })
    }

    /// Underflow-checked component-wise subtraction.
    pub const fn checked_sub(self, rhs: Self) -> Option<Self> {
        let Some(compute_fuel) = self.compute_fuel.checked_sub(rhs.compute_fuel) else {
            return None;
        };
        let Some(memory_bytes) = self.memory_bytes.checked_sub(rhs.memory_bytes) else {
            return None;
        };
        let Some(storage_bytes) = self.storage_bytes.checked_sub(rhs.storage_bytes) else {
            return None;
        };
        let Some(ingress_bandwidth_bps) = self
            .ingress_bandwidth_bps
            .checked_sub(rhs.ingress_bandwidth_bps)
        else {
            return None;
        };
        let Some(egress_bandwidth_bps) = self
            .egress_bandwidth_bps
            .checked_sub(rhs.egress_bandwidth_bps)
        else {
            return None;
        };
        let Some(concurrent_slots) = self.concurrent_slots.checked_sub(rhs.concurrent_slots) else {
            return None;
        };
        Some(Self {
            compute_fuel,
            memory_bytes,
            storage_bytes,
            ingress_bandwidth_bps,
            egress_bandwidth_bps,
            concurrent_slots,
        })
    }

    /// Saturating component-wise subtraction.
    #[must_use]
    pub const fn saturating_sub(self, rhs: Self) -> Self {
        Self {
            compute_fuel: self.compute_fuel.saturating_sub(rhs.compute_fuel),
            memory_bytes: self.memory_bytes.saturating_sub(rhs.memory_bytes),
            storage_bytes: self.storage_bytes.saturating_sub(rhs.storage_bytes),
            ingress_bandwidth_bps: self
                .ingress_bandwidth_bps
                .saturating_sub(rhs.ingress_bandwidth_bps),
            egress_bandwidth_bps: self
                .egress_bandwidth_bps
                .saturating_sub(rhs.egress_bandwidth_bps),
            concurrent_slots: self.concurrent_slots.saturating_sub(rhs.concurrent_slots),
        }
    }

    /// Overflow-checked scalar multiplication across all six dimensions.
    pub const fn checked_mul_scalar(self, factor: u64) -> Option<Self> {
        let Some(compute_fuel) = self.compute_fuel.checked_mul(factor) else {
            return None;
        };
        let Some(memory_bytes) = self.memory_bytes.checked_mul(factor) else {
            return None;
        };
        let Some(storage_bytes) = self.storage_bytes.checked_mul(factor) else {
            return None;
        };
        let Some(ingress_bandwidth_bps) = self.ingress_bandwidth_bps.checked_mul(factor) else {
            return None;
        };
        let Some(egress_bandwidth_bps) = self.egress_bandwidth_bps.checked_mul(factor) else {
            return None;
        };
        let Some(concurrent_slots) = self.concurrent_slots.checked_mul(factor) else {
            return None;
        };
        Some(Self {
            compute_fuel,
            memory_bytes,
            storage_bytes,
            ingress_bandwidth_bps,
            egress_bandwidth_bps,
            concurrent_slots,
        })
    }

    /// Returns `true` iff every dimension is zero.
    pub const fn is_zero(&self) -> bool {
        self.compute_fuel == 0
            && self.memory_bytes == 0
            && self.storage_bytes == 0
            && self.ingress_bandwidth_bps == 0
            && self.egress_bandwidth_bps == 0
            && self.concurrent_slots == 0
    }

    /// Returns the first dimension in [`ResourceDimension::ALL`] equal to zero, if any.
    pub const fn first_zero_dimension(&self) -> Option<ResourceDimension> {
        if self.compute_fuel == 0 {
            return Some(ResourceDimension::ComputeFuel);
        }
        if self.memory_bytes == 0 {
            return Some(ResourceDimension::MemoryBytes);
        }
        if self.storage_bytes == 0 {
            return Some(ResourceDimension::StorageBytes);
        }
        if self.ingress_bandwidth_bps == 0 {
            return Some(ResourceDimension::IngressBandwidthBps);
        }
        if self.egress_bandwidth_bps == 0 {
            return Some(ResourceDimension::EgressBandwidthBps);
        }
        if self.concurrent_slots == 0 {
            return Some(ResourceDimension::ConcurrentSlots);
        }
        None
    }

    /// Returns `true` iff at least one dimension is zero.
    pub const fn has_zero_dimension(&self) -> bool {
        self.first_zero_dimension().is_some()
    }

    /// Returns `true` iff all six dimensions are strictly positive (`> 0`).
    pub const fn all_nonzero(&self) -> bool {
        !self.has_zero_dimension()
    }

    /// Returns `true` iff `self[d] <= ceiling[d]` for ALL six dimensions.
    pub const fn is_dominated_by(&self, ceiling: &Self) -> bool {
        self.first_exceeding_dimension(ceiling).is_none()
    }

    /// Return the first `(dimension, self_val, ceiling_val)` where `self_val > ceiling_val`.
    pub const fn first_exceeding_dimension(
        &self,
        ceiling: &Self,
    ) -> Option<(ResourceDimension, u64, u64)> {
        if self.compute_fuel > ceiling.compute_fuel {
            return Some((
                ResourceDimension::ComputeFuel,
                self.compute_fuel,
                ceiling.compute_fuel,
            ));
        }
        if self.memory_bytes > ceiling.memory_bytes {
            return Some((
                ResourceDimension::MemoryBytes,
                self.memory_bytes,
                ceiling.memory_bytes,
            ));
        }
        if self.storage_bytes > ceiling.storage_bytes {
            return Some((
                ResourceDimension::StorageBytes,
                self.storage_bytes,
                ceiling.storage_bytes,
            ));
        }
        if self.ingress_bandwidth_bps > ceiling.ingress_bandwidth_bps {
            return Some((
                ResourceDimension::IngressBandwidthBps,
                self.ingress_bandwidth_bps,
                ceiling.ingress_bandwidth_bps,
            ));
        }
        if self.egress_bandwidth_bps > ceiling.egress_bandwidth_bps {
            return Some((
                ResourceDimension::EgressBandwidthBps,
                self.egress_bandwidth_bps,
                ceiling.egress_bandwidth_bps,
            ));
        }
        if self.concurrent_slots > ceiling.concurrent_slots {
            return Some((
                ResourceDimension::ConcurrentSlots,
                self.concurrent_slots,
                ceiling.concurrent_slots,
            ));
        }
        None
    }

    /// Component-wise minimum of two vectors.
    #[must_use]
    pub const fn component_min(self, other: Self) -> Self {
        const fn min_u64(a: u64, b: u64) -> u64 {
            if a < b { a } else { b }
        }
        Self {
            compute_fuel: min_u64(self.compute_fuel, other.compute_fuel),
            memory_bytes: min_u64(self.memory_bytes, other.memory_bytes),
            storage_bytes: min_u64(self.storage_bytes, other.storage_bytes),
            ingress_bandwidth_bps: min_u64(self.ingress_bandwidth_bps, other.ingress_bandwidth_bps),
            egress_bandwidth_bps: min_u64(self.egress_bandwidth_bps, other.egress_bandwidth_bps),
            concurrent_slots: min_u64(self.concurrent_slots, other.concurrent_slots),
        }
    }

    /// Compute the dominant `(dimension, ExactShare)` of `self` relative to `pool_capacity`.
    ///
    /// Fails closed with [`QuotaCapError::ZeroPoolDimension`] if any dimension
    /// of `pool_capacity` is zero. Ties break deterministically by earliest
    /// [`ResourceDimension::ALL`] index.
    pub fn dominant_dimension(
        &self,
        pool_capacity: &Self,
    ) -> Result<(ResourceDimension, ExactShare), QuotaCapError> {
        if let Some(dimension) = pool_capacity.first_zero_dimension() {
            return Err(QuotaCapError::ZeroPoolDimension { dimension });
        }
        let mut best_dim = ResourceDimension::ComputeFuel;
        let mut best_share = ExactShare::try_new(
            self.compute_fuel,
            pool_capacity.compute_fuel,
            ResourceDimension::ComputeFuel,
        )?;
        for dim in ResourceDimension::ALL {
            let share = ExactShare::try_new(self.get(dim), pool_capacity.get(dim), dim)?;
            if share > best_share {
                best_dim = dim;
                best_share = share;
            }
        }
        Ok((best_dim, best_share))
    }

    /// Compute the dominant [`ExactShare`] of `self` relative to `pool_capacity`.
    pub fn dominant_share(&self, pool_capacity: &Self) -> Result<ExactShare, QuotaCapError> {
        self.dominant_dimension(pool_capacity)
            .map(|(_, share)| share)
    }

    /// Maximum integer count of tasks with demand `task_demand` that fit inside `self`.
    ///
    /// Returns `None` if `task_demand.is_zero()`.
    pub fn max_tasks_fitting(&self, task_demand: &Self) -> Option<u64> {
        if task_demand.is_zero() {
            return None;
        }
        let mut max_tasks = u64::MAX;
        for dim in ResourceDimension::ALL {
            if let Some(fits) = self.get(dim).checked_div(task_demand.get(dim))
                && fits < max_tasks
            {
                max_tasks = fits;
            }
        }
        Some(max_tasks)
    }
}

/// Exact canonical rational share `(numerator / denominator)` with **zero floats**
/// and provably overflow-free `u128` cross-multiplication ordering.
///
/// Invariants maintained by every constructor:
/// 1. `denominator > 0`
/// 2. Canonical lowest terms (`numerator == 0` normalizes to `(0, 1)`; otherwise
///    both terms are divided by `gcd(numerator, denominator)`), so derived
///    `PartialEq`, `Eq`, and `Hash` agree identically with mathematical rational
///    equality (`Ord::cmp == Equal`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ExactShare {
    numerator: u64,
    denominator: u64,
}

impl ExactShare {
    /// Exact zero share (`0 / 1`).
    pub const ZERO: Self = Self {
        numerator: 0,
        denominator: 1,
    };

    /// Exact full-pool share (`1 / 1`).
    pub const ONE: Self = Self {
        numerator: 1,
        denominator: 1,
    };

    /// Construct a canonicalized [`ExactShare`], returning `None` iff `denominator == 0`.
    pub const fn new(numerator: u64, denominator: u64) -> Option<Self> {
        if denominator == 0 {
            return None;
        }
        if numerator == 0 {
            return Some(Self::ZERO);
        }
        let g = gcd_u64(numerator, denominator);
        Some(Self {
            numerator: numerator / g,
            denominator: denominator / g,
        })
    }

    /// Construct a canonicalized [`ExactShare`], mapping `denominator == 0` to
    /// [`QuotaCapError::ZeroPoolDimension`].
    pub const fn try_new(
        numerator: u64,
        denominator: u64,
        dimension: ResourceDimension,
    ) -> Result<Self, QuotaCapError> {
        match Self::new(numerator, denominator) {
            Some(share) => Ok(share),
            None => Err(QuotaCapError::ZeroPoolDimension { dimension }),
        }
    }

    /// Canonical reduced numerator.
    pub const fn numerator(self) -> u64 {
        self.numerator
    }

    /// Canonical reduced positive denominator (`>= 1`).
    pub const fn denominator(self) -> u64 {
        self.denominator
    }

    /// Returns `true` iff this share equals zero.
    pub const fn is_zero(self) -> bool {
        self.numerator == 0
    }

    /// Returns `true` iff `numerator > denominator` (share strictly exceeds `1`).
    pub const fn exceeds_one(self) -> bool {
        self.numerator > self.denominator
    }
}

impl Ord for ExactShare {
    fn cmp(&self, other: &Self) -> Ordering {
        let lhs = u128::from(self.numerator) * u128::from(other.denominator);
        let rhs = u128::from(other.numerator) * u128::from(self.denominator);
        lhs.cmp(&rhs)
    }
}

impl PartialOrd for ExactShare {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for ExactShare {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.numerator, self.denominator)
    }
}

const fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a
}

/// Typed fail-closed errors across `QuotaCapToken` and `DrfScheduler`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuotaCapError {
    /// Canonical CBOR encoding or strict decoding error.
    Cbor(CborError),
    /// Token format version is unsupported.
    UnsupportedVersion {
        /// Encoded version number.
        found: u32,
    },
    /// Required canonical CBOR field was missing.
    MissingField {
        /// Missing field name.
        field: &'static str,
    },
    /// Canonical CBOR map contained an unrecognized field.
    UnknownField {
        /// Unexpected field name.
        field: String,
    },
    /// A field failed structural, bounds, or character validation.
    InvalidField {
        /// Offending field name.
        field: &'static str,
        /// Validation failure detail.
        detail: String,
    },
    /// Token limits were all-zero (useless / invalid grant).
    ZeroLimits,
    /// Token TTL was zero milliseconds.
    ZeroTtl,
    /// Pool capacity contained a zero dimension (division by zero prohibited).
    ZeroPoolDimension {
        /// First zero dimension encountered.
        dimension: ResourceDimension,
    },
    /// Public key was a weak, small-order, or non-torsion-free Ed25519 point.
    WeakPublicKey {
        /// Field containing the weak key.
        field: &'static str,
    },
    /// Public key bytes were invalid or non-canonical.
    InvalidPublicKey {
        /// Field containing the invalid key.
        field: &'static str,
    },
    /// Underlying `LeaseToken` verification failed.
    InvalidLease(LeaseError),
    /// Token TTL exceeded the bound lease token's `granted_ttl_ms`.
    TtlExceedsLease {
        /// Token's `granted_ttl_ms`.
        token_ttl_ms: u64,
        /// Lease token's `granted_ttl_ms`.
        lease_ttl_ms: u64,
    },
    /// Attenuating signer key did not match parent token's `holder_pk`.
    SignerNotParentHolder,
    /// Child token attempted to widen a resource dimension beyond its parent.
    LimitWidening {
        /// Dimension widened.
        dimension: ResourceDimension,
        /// Parent ceiling.
        parent: u64,
        /// Child requested ceiling.
        child: u64,
    },
    /// Child token attempted to widen TTL beyond its parent.
    TtlWidening {
        /// Parent TTL in ms.
        parent_ttl_ms: u64,
        /// Child TTL in ms.
        child_ttl_ms: u64,
    },
    /// Child token attempted to escape parent's delimiter-guarded scope hierarchy.
    ScopeWidening {
        /// Parent scope string.
        parent_scope: String,
        /// Child scope string.
        child_scope: String,
    },
    /// Chain depth exceeded [`MAX_QUOTA_CHAIN_DEPTH`].
    ChainDepthExceeded {
        /// Attempted depth.
        depth: u8,
        /// Maximum permitted depth.
        max_depth: u8,
    },
    /// Verification chain slice was empty.
    EmptyChain,
    /// Root token carried a non-`None` `parent_digest`.
    RootHasParentDigest,
    /// Root token's `issuer_pk` did not match `trusted_root_pk`.
    UntrustedRootIssuer,
    /// Token's `chain_depth` disagreed with its index in the chain.
    ChainDepthMismatch {
        /// Expected zero-based chain depth.
        expected: u8,
        /// Actual depth recorded in token.
        actual: u8,
    },
    /// Strict Ed25519 signature verification failed at chain index `depth`.
    InvalidSignature {
        /// Zero-based chain index where verification failed.
        depth: u8,
    },
    /// Token link's `parent_digest` did not equal the preceding token's `digest()`.
    ParentDigestMismatch {
        /// Zero-based chain index of the mismatched child.
        depth: u8,
    },
    /// Token link's `issuer_pk` did not equal the preceding token's `holder_pk`.
    IssuerChainMismatch {
        /// Zero-based chain index of the broken delegation link.
        depth: u8,
    },
    /// Token link's lease binding (`lease_id`, `lease_digest`, `lease_epoch`, or window) mismatched.
    LeaseMismatch {
        /// Mismatched lease field.
        field: &'static str,
        /// Zero-based chain index (`0` for top-level window mismatch).
        depth: u8,
    },
    /// Bound lease has been explicitly revoked or cancelled.
    LeaseRevoked {
        /// Revoked lease identifier.
        lease_id: LeaseId,
    },
    /// Bound lease epoch is older than the active monotonic fence epoch.
    StaleLeaseEpoch {
        /// Presented lease epoch.
        presented: u64,
        /// Current active fence epoch.
        active: u64,
    },
    /// Caller's `now_mono_ms` preceded the local lease window anchor.
    ClockBeforeWindowAnchor {
        /// Window anchor timestamp.
        anchor_mono_ms: u64,
        /// Caller-supplied monotonic timestamp.
        now_mono_ms: u64,
    },
    /// Bound lease window or attenuated leaf effective deadline expired.
    LeaseExpired {
        /// Caller-supplied monotonic timestamp.
        now_mono_ms: u64,
        /// Effective monotonic expiry deadline (`min(window.deadline, anchor + leaf.ttl)`).
        deadline_mono_ms: u64,
    },
    /// Attempted to register a tenant identifier already present in [`DrfScheduler`].
    DuplicateTenant {
        /// Duplicate tenant identifier.
        tenant_id: String,
    },
    /// Named tenant was not found in [`DrfScheduler`].
    UnknownTenant {
        /// Missing tenant identifier.
        tenant_id: String,
    },
    /// Task or allocation demand vector was all-zero.
    ZeroDemand,
    /// Allocation would exceed the tenant's verified `QuotaCapToken` hard ceiling.
    QuotaCeilingExceeded {
        /// Exceeded resource dimension.
        dimension: ResourceDimension,
        /// Requested cumulative total.
        requested_total: u64,
        /// Hard ceiling from `QuotaCapToken`.
        ceiling: u64,
    },
    /// Allocation exceeded currently available pool capacity.
    PoolCapacityExhausted {
        /// Exhausted resource dimension.
        dimension: ResourceDimension,
        /// Requested increment.
        requested: u64,
        /// Remaining available pool capacity.
        available: u64,
    },
    /// Attempted to release more capacity than a tenant currently holds (fail-closed).
    OverRelease {
        /// Dimension where release exceeded allocation.
        dimension: ResourceDimension,
        /// Currently allocated amount.
        allocated: u64,
        /// Attempted release amount.
        released: u64,
    },
    /// Attempted to regress a monotonic lease fence epoch in [`DrfScheduler`].
    FenceEpochRegression {
        /// Current active epoch in the scheduler.
        current_epoch: u64,
        /// Lower epoch supplied by caller.
        requested_epoch: u64,
    },
    /// Checked resource arithmetic overflowed `u64::MAX`.
    ArithmeticOverflow,
}

impl QuotaCapError {
    /// Stable machine-readable error code.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Cbor(_) => "cbor_error",
            Self::UnsupportedVersion { .. } => "unsupported_version",
            Self::MissingField { .. } => "missing_field",
            Self::UnknownField { .. } => "unknown_field",
            Self::InvalidField { .. } => "invalid_field",
            Self::ZeroLimits => "zero_limits",
            Self::ZeroTtl => "zero_ttl",
            Self::ZeroPoolDimension { .. } => "zero_pool_dimension",
            Self::WeakPublicKey { .. } => "weak_public_key",
            Self::InvalidPublicKey { .. } => "invalid_public_key",
            Self::InvalidLease(_) => "invalid_lease",
            Self::TtlExceedsLease { .. } => "ttl_exceeds_lease",
            Self::SignerNotParentHolder => "signer_not_parent_holder",
            Self::LimitWidening { .. } => "limit_widening",
            Self::TtlWidening { .. } => "ttl_widening",
            Self::ScopeWidening { .. } => "scope_widening",
            Self::ChainDepthExceeded { .. } => "chain_depth_exceeded",
            Self::EmptyChain => "empty_chain",
            Self::RootHasParentDigest => "root_has_parent_digest",
            Self::UntrustedRootIssuer => "untrusted_root_issuer",
            Self::ChainDepthMismatch { .. } => "chain_depth_mismatch",
            Self::InvalidSignature { .. } => "invalid_signature",
            Self::ParentDigestMismatch { .. } => "parent_digest_mismatch",
            Self::IssuerChainMismatch { .. } => "issuer_chain_mismatch",
            Self::LeaseMismatch { .. } => "lease_mismatch",
            Self::LeaseRevoked { .. } => "lease_revoked",
            Self::StaleLeaseEpoch { .. } => "stale_lease_epoch",
            Self::ClockBeforeWindowAnchor { .. } => "clock_before_window_anchor",
            Self::LeaseExpired { .. } => "lease_expired",
            Self::DuplicateTenant { .. } => "duplicate_tenant",
            Self::UnknownTenant { .. } => "unknown_tenant",
            Self::ZeroDemand => "zero_demand",
            Self::QuotaCeilingExceeded { .. } => "quota_ceiling_exceeded",
            Self::PoolCapacityExhausted { .. } => "pool_capacity_exhausted",
            Self::OverRelease { .. } => "over_release",
            Self::FenceEpochRegression { .. } => "fence_epoch_regression",
            Self::ArithmeticOverflow => "arithmetic_overflow",
        }
    }
}

impl fmt::Display for QuotaCapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cbor(err) => write!(f, "canonical CBOR error: {err}"),
            Self::UnsupportedVersion { found } => {
                write!(
                    f,
                    "unsupported QuotaCap version {found} (expected {QUOTA_CAP_VERSION})"
                )
            }
            Self::MissingField { field } => write!(f, "missing required field `{field}`"),
            Self::UnknownField { field } => write!(f, "unknown critical field `{field}`"),
            Self::InvalidField { field, detail } => write!(f, "invalid field `{field}`: {detail}"),
            Self::ZeroLimits => f.write_str("QuotaCap limits vector cannot be all-zero"),
            Self::ZeroTtl => f.write_str("QuotaCap granted_ttl_ms must be > 0"),
            Self::ZeroPoolDimension { dimension } => {
                write!(f, "DRF pool capacity dimension `{dimension}` must be > 0")
            }
            Self::WeakPublicKey { field } => {
                write!(f, "weak or torsion Ed25519 public key in `{field}`")
            }
            Self::InvalidPublicKey { field } => {
                write!(f, "invalid Ed25519 public key in `{field}`")
            }
            Self::InvalidLease(err) => write!(f, "bound lease verification failed: {err}"),
            Self::TtlExceedsLease {
                token_ttl_ms,
                lease_ttl_ms,
            } => write!(
                f,
                "QuotaCap TTL {token_ttl_ms} ms exceeds bound lease TTL {lease_ttl_ms} ms"
            ),
            Self::SignerNotParentHolder => {
                f.write_str("attenuation signer key does not match parent token holder_pk")
            }
            Self::LimitWidening {
                dimension,
                parent,
                child,
            } => write!(
                f,
                "child QuotaCap widened `{dimension}` ({child} > parent ceiling {parent})"
            ),
            Self::TtlWidening {
                parent_ttl_ms,
                child_ttl_ms,
            } => write!(
                f,
                "child QuotaCap widened TTL ({child_ttl_ms} ms > parent {parent_ttl_ms} ms)"
            ),
            Self::ScopeWidening {
                parent_scope,
                child_scope,
            } => write!(
                f,
                "child scope `{child_scope}` is not a valid sub-scope of `{parent_scope}`"
            ),
            Self::ChainDepthExceeded { depth, max_depth } => {
                write!(
                    f,
                    "QuotaCap chain depth {depth} exceeds maximum {max_depth}"
                )
            }
            Self::EmptyChain => f.write_str("QuotaCap verification chain cannot be empty"),
            Self::RootHasParentDigest => {
                f.write_str("root QuotaCap token must not carry parent_digest")
            }
            Self::UntrustedRootIssuer => {
                f.write_str("root QuotaCap issuer_pk does not match trusted_root_pk")
            }
            Self::ChainDepthMismatch { expected, actual } => write!(
                f,
                "QuotaCap chain_depth mismatch: expected {expected}, got {actual}"
            ),
            Self::InvalidSignature { depth } => {
                write!(
                    f,
                    "invalid Ed25519 signature at QuotaCap chain depth {depth}"
                )
            }
            Self::ParentDigestMismatch { depth } => {
                write!(f, "parent_digest mismatch at QuotaCap chain depth {depth}")
            }
            Self::IssuerChainMismatch { depth } => {
                write!(
                    f,
                    "issuer_pk != parent holder_pk at QuotaCap chain depth {depth}"
                )
            }
            Self::LeaseMismatch { field, depth } => {
                write!(f, "lease binding `{field}` mismatch at chain depth {depth}")
            }
            Self::LeaseRevoked { lease_id } => write!(f, "bound lease {lease_id} has been revoked"),
            Self::StaleLeaseEpoch { presented, active } => {
                write!(f, "stale lease epoch {presented} (active fence {active})")
            }
            Self::ClockBeforeWindowAnchor {
                anchor_mono_ms,
                now_mono_ms,
            } => write!(
                f,
                "monotonic clock {now_mono_ms} ms precedes window anchor {anchor_mono_ms} ms"
            ),
            Self::LeaseExpired {
                now_mono_ms,
                deadline_mono_ms,
            } => write!(
                f,
                "QuotaCap effective lease deadline {deadline_mono_ms} ms expired at {now_mono_ms} ms"
            ),
            Self::DuplicateTenant { tenant_id } => {
                write!(f, "tenant `{tenant_id}` is already registered")
            }
            Self::UnknownTenant { tenant_id } => write!(f, "unknown tenant `{tenant_id}`"),
            Self::ZeroDemand => f.write_str("DRF task or allocation demand cannot be all-zero"),
            Self::QuotaCeilingExceeded {
                dimension,
                requested_total,
                ceiling,
            } => write!(
                f,
                "allocation total {requested_total} exceeds QuotaCap ceiling {ceiling} on `{dimension}`"
            ),
            Self::PoolCapacityExhausted {
                dimension,
                requested,
                available,
            } => write!(
                f,
                "pool capacity exhausted on `{dimension}` (requested {requested}, available {available})"
            ),
            Self::OverRelease {
                dimension,
                allocated,
                released,
            } => write!(
                f,
                "over-release rejected on `{dimension}` (released {released} > allocated {allocated})"
            ),
            Self::FenceEpochRegression {
                current_epoch,
                requested_epoch,
            } => write!(
                f,
                "lease fence epoch regression rejected ({requested_epoch} < {current_epoch})"
            ),
            Self::ArithmeticOverflow => f.write_str("resource vector arithmetic overflow"),
        }
    }
}

impl std::error::Error for QuotaCapError {}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod serde_tests {
    use super::*;

    #[test]
    fn resource_vector_rejects_unknown_fields() {
        let vec = ResourceVector {
            compute_fuel: 1_000,
            memory_bytes: 2_048,
            storage_bytes: 4_096,
            ingress_bandwidth_bps: 512,
            egress_bandwidth_bps: 1_024,
            concurrent_slots: 4,
        };
        let mut value = serde_json::to_value(vec).unwrap();
        let round_tripped: ResourceVector = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(round_tripped, vec);

        value
            .as_object_mut()
            .unwrap()
            .insert("unexpected_dimension".to_owned(), serde_json::json!(999));
        let err = serde_json::from_value::<ResourceVector>(value).unwrap_err();
        assert!(err.to_string().contains("unknown field"));
    }

    #[test]
    fn resource_dimension_rejects_unknown_variant() {
        let encoded = serde_json::to_string(&ResourceDimension::ComputeFuel).unwrap();
        assert_eq!(encoded, r#""compute_fuel""#);
        let decoded: ResourceDimension = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, ResourceDimension::ComputeFuel);

        let err = serde_json::from_str::<ResourceDimension>(r#""gpu_credits""#).unwrap_err();
        assert!(err.to_string().contains("unknown variant"));
    }
}
