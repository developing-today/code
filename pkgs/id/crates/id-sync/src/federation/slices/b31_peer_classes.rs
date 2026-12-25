//! Core directional peer-class behavior and the unknown-peer default
//! (slice B31, #10186; design: part-b versioned design, wire/data model,
//! statements S1.1–S1.11).
//!
//! Trust classes are directional policy labels, never cryptographic
//! facts. This module is the pure policy matrix: given a peer's
//! configured [`PeerPolicy`], a direction, an operation, and — for
//! inbound acceptance — the evidence produced by the universal
//! signed-and-validated gate, it decides whether the operation is
//! allowed. It performs no I/O and no cryptography itself; the gate
//! (slice B32) supplies the evidence, this matrix supplies the policy.
//!
//! The rules, exactly as settled in the design:
//!
//! - `fully_trusted` is configured bidirectional policy, never a
//!   bypass: it permits only the operations explicitly configured for
//!   the peer, and inbound acceptance still requires the full gate
//!   (valid signature, authorized signer, semantic validation, scope
//!   authorization) to pass.
//! - `send_only` permits local outbound sends and rejects
//!   peer-originated accepted data, whatever the gate evidence says.
//! - `accept_signed_from` permits configured inbound objects only
//!   after the full gate passes; it grants no outbound send by itself.
//! - An unknown peer — no policy at all, an explicit
//!   [`PeerClass::Unknown`] policy, or a policy outside its validity
//!   window — defaults to no acceptance and no send.
//! - No class grants query relay, completeness authority, or
//!   cross-tenant access by itself: relay requires a separate,
//!   explicit relay grant recorded on a policy that permits outbound
//!   operations. Completeness and cross-tenant access are never granted
//!   by a peer class.
//!
//! Class changes are versioned per peer ([`PeerPolicy::policy_version`]);
//! this matrix evaluates one policy snapshot at one instant, so a
//! demotion or revocation takes effect as soon as the caller evaluates
//! against the new snapshot.

use std::collections::BTreeSet;

/// A peer's trust class: a directional policy label, never a
/// cryptographic fact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PeerClass {
    /// Broad configured operations in both directions, subject to the
    /// configured operation set and — inbound — the full gate. Never
    /// a validation bypass.
    FullyTrusted,
    /// Local outbound sends only; peer-originated data is never
    /// accepted.
    SendOnly,
    /// Inbound acceptance only, and only for objects that pass the
    /// full signed-and-validated gate.
    AcceptSignedFrom,
    /// No configured trust. The restrictive default for any peer the
    /// local node has no policy for.
    Unknown,
}

impl PeerClass {
    /// Stable snake_case label matching the design wire vocabulary.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FullyTrusted => "fully_trusted",
            Self::SendOnly => "send_only",
            Self::AcceptSignedFrom => "accept_signed_from",
            Self::Unknown => "unknown",
        }
    }
}

/// The direction an operation moves data, relative to the local node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Direction {
    /// Peer-originated data arriving at the local node (acceptance).
    Inbound,
    /// Locally originated data sent to the peer.
    Outbound,
}

/// An operation the peer-class matrix can decide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Operation {
    /// Accept a peer-originated signed object into local accepted
    /// data. Inbound only.
    AcceptData,
    /// Send a locally originated object to the peer. Outbound only.
    SendData,
    /// Relay a third party's query through / to this peer. Never
    /// granted by a class alone; needs a separate relay grant.
    QueryRelay,
    /// Treat the peer as authoritative for completeness claims. Never
    /// granted by a peer class.
    CompletenessAuthority,
    /// Access across a tenant boundary via this peer. Never granted
    /// by a peer class.
    CrossTenantAccess,
}

impl Operation {
    /// Stable snake_case label for metrics and structured policy logs.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AcceptData => "accept_data",
            Self::SendData => "send_data",
            Self::QueryRelay => "query_relay",
            Self::CompletenessAuthority => "completeness_authority",
            Self::CrossTenantAccess => "cross_tenant_access",
        }
    }

    /// The only direction in which this operation is meaningful.
    #[must_use]
    pub const fn direction(self) -> Direction {
        match self {
            Self::AcceptData => Direction::Inbound,
            Self::SendData | Self::QueryRelay => Direction::Outbound,
            Self::CompletenessAuthority | Self::CrossTenantAccess => Direction::Inbound,
        }
    }
}

/// Evidence from the universal signed-and-validated gate for one
/// inbound object. Every field must hold before any class may accept
/// the object; `fully_trusted` does not waive any of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct GateEvidence {
    /// The object's signature verified under the claimed signer's key.
    pub signature_valid: bool,
    /// The signer is the peer (or an identity the peer is bound to)
    /// and is authorized for this kind of object.
    pub signer_authorized: bool,
    /// The object passed semantic validation for its type.
    pub semantically_valid: bool,
    /// The object is inside the scope the peer is configured for.
    pub scope_authorized: bool,
}

impl GateEvidence {
    /// The all-pass evidence: every gate check held.
    #[must_use]
    pub const fn all_pass() -> Self {
        Self {
            signature_valid: true,
            signer_authorized: true,
            semantically_valid: true,
            scope_authorized: true,
        }
    }

    /// Whether every gate check held.
    #[must_use]
    pub const fn passed(&self) -> bool {
        self.signature_valid
            && self.signer_authorized
            && self.semantically_valid
            && self.scope_authorized
    }

    /// Number of gate checks that failed (`0` when [`Self::passed`] is true).
    #[must_use]
    pub const fn failed_count(&self) -> usize {
        (!self.signature_valid as usize)
            + (!self.signer_authorized as usize)
            + (!self.semantically_valid as usize)
            + (!self.scope_authorized as usize)
    }
}

/// One peer's configured policy snapshot (design `PeerPolicy`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerPolicy {
    /// The peer this policy governs (an opaque local identifier).
    pub peer_id: String,
    /// The peer's trust class.
    pub class: PeerClass,
    /// The operations explicitly configured for this peer. A class
    /// permits at most these; an operation absent from this set is
    /// denied even for `fully_trusted`.
    pub operations: BTreeSet<Operation>,
    /// Separate, explicit relay grant. No class sets this by itself;
    /// it is recorded only when relay was granted independently of
    /// the peer's class.
    pub relay_granted: bool,
    /// The scope this policy applies to (an opaque local scope id).
    pub scope: String,
    /// Monotonic per-peer policy version; a class change or demotion
    /// is a new version, never an in-place edit of a snapshot.
    pub policy_version: u64,
    /// First instant (unix seconds) the policy is in force, if bounded.
    pub valid_from: Option<u64>,
    /// Instant (unix seconds) at which the policy stops being in
    /// force, if bounded. At or after it the peer is unknown.
    pub expires_at: Option<u64>,
}

impl PeerPolicy {
    /// Whether the policy is in force at `now` (unix seconds).
    #[must_use]
    pub const fn in_force_at(&self, now: u64) -> bool {
        if let Some(from) = self.valid_from
            && now < from
        {
            return false;
        }
        if let Some(until) = self.expires_at
            && now >= until
        {
            return false;
        }
        true
    }
}

/// The matrix's verdict for one (peer, operation, evidence) question.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Decision {
    /// The operation may proceed.
    Allow,
    /// The operation must not proceed.
    Deny(DenyReason),
}

impl Decision {
    /// Whether the policy matrix allowed the operation.
    #[must_use]
    pub const fn is_allowed(self) -> bool {
        matches!(self, Self::Allow)
    }

    /// The structured denial reason, or `None` when allowed.
    #[must_use]
    pub const fn deny_reason(self) -> Option<DenyReason> {
        match self {
            Self::Allow => None,
            Self::Deny(reason) => Some(reason),
        }
    }
}

/// Why the matrix denied an operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DenyReason {
    /// No policy for the peer, an explicit unknown class, or a policy
    /// outside its validity window: the restrictive default.
    UnknownPeer,
    /// The operation is not in the peer's configured operation set.
    NotConfigured,
    /// The peer's class never permits this operation in this
    /// direction (e.g. `send_only` inbound, `accept_signed_from`
    /// outbound).
    ClassForbids,
    /// Inbound acceptance was asked for without the full gate
    /// passing. Applies to every class, `fully_trusted` included.
    GateNotPassed,
    /// The operation is one no peer class grants by itself (relay
    /// without a separate grant, completeness authority,
    /// cross-tenant access).
    NotGrantedByClass,
    /// The operation was evaluated in a direction it does not have.
    WrongDirection,
}

impl DenyReason {
    /// Stable snake_case label for metrics and structured policy logs.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UnknownPeer => "unknown_peer",
            Self::NotConfigured => "not_configured",
            Self::ClassForbids => "class_forbids",
            Self::GateNotPassed => "gate_not_passed",
            Self::NotGrantedByClass => "not_granted_by_class",
            Self::WrongDirection => "wrong_direction",
        }
    }
}

/// Decide one operation for one peer.
///
/// `policy` is the peer's current policy snapshot, or `None` for a
/// peer the local node has no policy for (unknown). `gate` is the
/// gate evidence for the object in question; it is consulted only
/// for inbound acceptance and ignored for outbound sends, which are
/// locally originated and signed before admission by the local gate
/// on the producing side. `now` is unix seconds, used only for the
/// policy validity window.
#[must_use]
pub fn decide(
    policy: Option<&PeerPolicy>,
    operation: Operation,
    direction: Direction,
    gate: &GateEvidence,
    now: u64,
) -> Decision {
    if direction != operation.direction() {
        return Decision::Deny(DenyReason::WrongDirection);
    }
    let Some(policy) = policy.filter(|p| p.in_force_at(now)) else {
        return Decision::Deny(DenyReason::UnknownPeer);
    };
    if policy.class == PeerClass::Unknown {
        return Decision::Deny(DenyReason::UnknownPeer);
    }
    match operation {
        Operation::AcceptData => decide_accept(policy, gate),
        Operation::SendData => decide_send(policy),
        Operation::QueryRelay => {
            // The class gate precedes the relay grant: a class that
            // forbids outbound operations (`accept_signed_from`) may
            // not query relay however the grant is recorded — the
            // grant enables relay for classes whose direction permits
            // it, it does not lift a class prohibition.
            if policy.class == PeerClass::AcceptSignedFrom {
                Decision::Deny(DenyReason::ClassForbids)
            } else if policy.relay_granted {
                Decision::Allow
            } else {
                Decision::Deny(DenyReason::NotGrantedByClass)
            }
        }
        Operation::CompletenessAuthority | Operation::CrossTenantAccess => {
            Decision::Deny(DenyReason::NotGrantedByClass)
        }
    }
}

/// Inbound acceptance: class first, then configuration, then the
/// gate — the gate is never waived, for any class.
fn decide_accept(policy: &PeerPolicy, gate: &GateEvidence) -> Decision {
    match policy.class {
        PeerClass::SendOnly | PeerClass::Unknown => Decision::Deny(DenyReason::ClassForbids),
        PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom => {
            if !policy.operations.contains(&Operation::AcceptData) {
                Decision::Deny(DenyReason::NotConfigured)
            } else if !gate.passed() {
                Decision::Deny(DenyReason::GateNotPassed)
            } else {
                Decision::Allow
            }
        }
    }
}

/// Outbound send: `accept_signed_from` grants no send; the other
/// non-unknown classes send only when send is configured.
fn decide_send(policy: &PeerPolicy) -> Decision {
    match policy.class {
        PeerClass::AcceptSignedFrom | PeerClass::Unknown => {
            Decision::Deny(DenyReason::ClassForbids)
        }
        PeerClass::FullyTrusted | PeerClass::SendOnly => {
            if policy.operations.contains(&Operation::SendData) {
                Decision::Allow
            } else {
                Decision::Deny(DenyReason::NotConfigured)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peer_class_operation_deny_reason_and_gate_helpers() {
        assert_eq!(PeerClass::FullyTrusted.as_str(), "fully_trusted");
        assert_eq!(PeerClass::SendOnly.as_str(), "send_only");
        assert_eq!(PeerClass::AcceptSignedFrom.as_str(), "accept_signed_from");
        assert_eq!(PeerClass::Unknown.as_str(), "unknown");

        assert_eq!(Operation::AcceptData.as_str(), "accept_data");
        assert_eq!(Operation::SendData.as_str(), "send_data");
        assert_eq!(Operation::QueryRelay.as_str(), "query_relay");
        assert_eq!(
            Operation::CompletenessAuthority.as_str(),
            "completeness_authority"
        );
        assert_eq!(Operation::CrossTenantAccess.as_str(), "cross_tenant_access");

        assert_eq!(GateEvidence::all_pass().failed_count(), 0);
        assert_eq!(GateEvidence::default().failed_count(), 4);
        let partial = GateEvidence {
            signature_valid: true,
            signer_authorized: false,
            semantically_valid: true,
            scope_authorized: false,
        };
        assert_eq!(partial.failed_count(), 2);

        let allow = Decision::Allow;
        assert!(allow.is_allowed());
        assert_eq!(allow.deny_reason(), None);

        let deny = decide(
            None,
            Operation::AcceptData,
            Direction::Inbound,
            &GateEvidence::all_pass(),
            100,
        );
        assert!(!deny.is_allowed());
        assert_eq!(deny.deny_reason(), Some(DenyReason::UnknownPeer));
        assert_eq!(DenyReason::UnknownPeer.as_str(), "unknown_peer");
        assert_eq!(DenyReason::GateNotPassed.as_str(), "gate_not_passed");
        assert_eq!(DenyReason::WrongDirection.as_str(), "wrong_direction");
    }
}
