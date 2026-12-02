//! Canonical reconciliation model types (SEC-02 / SEC-03), owned by
//! REC step 1 (#18363) and coordinated with #9158.
//!
//! These are the ONLY canonical credential/provider model types the
//! reconciliation slices consume. `reconcile::contract` re-exports
//! them; it must never define a competing model. Everything here is a
//! pure typed contract: no provider calls, no persistence, no secret
//! values — field payloads are synthetic stand-ins or encrypted
//! artifact references, and a resolved secret value never appears in
//! any of these types.

use std::collections::BTreeMap;
use std::fmt;

/// The two peers a reconciliation pair binds. Display names are the
/// design's: OP (1Password) and BW/BWS (Bitwarden / Bitwarden Secrets).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Peer {
    Op,
    Bw,
}

impl Peer {
    pub fn as_str(&self) -> &'static str {
        match self {
            Peer::Op => "op",
            Peer::Bw => "bw",
        }
    }
}

impl fmt::Display for Peer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A logical item identity, stable across peers and renames. A title
/// is never an identity: independently created same-title records on
/// two peers have different logical IDs until a reviewed match or a
/// strong native binding pairs them.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LogicalId(pub String);

/// A provider-native identity plus the revision evidence observed
/// with it. Native-ID-safe operations address an item through this
/// binding, never through its name/title.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct NativeBinding {
    pub peer: Peer,
    pub native_id: String,
    pub revision: Revision,
}

/// An opaque provider revision token. Revisions are compared for
/// equality only; no ordering or timestamp semantics attach to them,
/// and no timestamp ever selects a truth winner.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Revision(pub String);

/// A reconciliation scope: the declared set of items a run may
/// observe. Completeness is a property of a scope, tracked by
/// [`ScopeWatermark`] separately from any item base.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ScopeId(pub String);

/// A scope epoch: bumped whenever the scope's membership contract
/// changes, so evidence gathered under an older epoch cannot prove
/// absence under the current one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ScopeEpoch(pub u64);

/// Version of the reversible field mapping between peers. Plans and
/// bases bind the mapping version they were computed under; a
/// mismatch refuses rather than reinterpret fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MappingVersion(pub u32);

/// Version of the reconciliation policy (guard requirements, history
/// destinations, authority rules) a plan or base was computed under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PolicyVersion(pub u32);

/// A typed field payload for synthetic contract work. `Null` and
/// `Empty` are distinct, genuinely observed states — neither is
/// `Absent`. Real payloads travel as [`EncryptedRef`]s; this enum
/// exists so contract tests can state exact values without handling
/// secret material.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldValue {
    /// An explicitly stored null.
    Null,
    /// An explicitly stored empty value.
    Empty,
    /// A present synthetic value (test/contract material only).
    Present(String),
}

/// The observation state of one field (or one item) on one peer,
/// exactly as the acceptance contract defines it:
///
/// `Observation<T> = Known(T) | Absent | Inaccessible | Unknown |
/// Unsupported`.
///
/// `Known` includes typed null and empty values; those are not
/// `Absent`. An inaccessible field is not a missing field, and no
/// non-`Known` state is ever deletion authority.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Observation<T> {
    Known(T),
    Absent,
    Inaccessible,
    Unknown,
    Unsupported,
}

impl<T> Observation<T> {
    /// True only for a fully observed value.
    pub fn is_known(&self) -> bool {
        matches!(self, Observation::Known(_))
    }

    /// True for any state that must hold a decision rather than feed
    /// it: inaccessible, unknown, or unsupported observations.
    pub fn is_hold(&self) -> bool {
        matches!(
            self,
            Observation::Inaccessible | Observation::Unknown | Observation::Unsupported
        )
    }
}

/// One field's observed state on one peer.
pub type FieldState = Observation<FieldValue>;

/// A reference to an encrypted artifact (payload, journal frame,
/// history snapshot). Carries identity and integrity digest only —
/// never plaintext, and never a hash *of a secret value* used as an
/// equality oracle outside the artifact store.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EncryptedRef {
    pub id: String,
    pub digest: String,
}

/// Proof that a peer read back a specific native item at a specific
/// revision: the readback half of every guard story. An accepted
/// write reply is not a readback proof.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadbackProof {
    pub peer: Peer,
    pub native_id: String,
    pub revision: Revision,
    pub digest: String,
}

/// The verified base a paired item reconciles against: logical ID,
/// both peers' native ID/revision evidence, scope epoch, mapping and
/// policy versions, the encrypted payload reference, the durable
/// event prefix length the base is built on, and both peers'
/// readback proofs. Item identity and scope completeness are
/// separate invariants — see [`ScopeWatermark`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedItemBase {
    pub logical_id: LogicalId,
    pub left: NativeBinding,
    pub right: NativeBinding,
    pub scope: ScopeId,
    pub scope_epoch: ScopeEpoch,
    pub mapping_version: MappingVersion,
    pub policy_version: PolicyVersion,
    pub payload_ref: EncryptedRef,
    pub event_prefix_len: u64,
    pub readbacks: Vec<ReadbackProof>,
}

impl VerifiedItemBase {
    /// The binding for one peer, if this base covers it.
    pub fn binding(&self, peer: Peer) -> Option<&NativeBinding> {
        if self.left.peer == peer {
            Some(&self.left)
        } else if self.right.peer == peer {
            Some(&self.right)
        } else {
            None
        }
    }

    /// A base is verified only when both bindings carry a readback
    /// proof at the bound revision. Anything less is a hold, not a
    /// base.
    pub fn is_verified(&self) -> bool {
        [self.left.peer, self.right.peer].iter().all(|peer| {
            let binding = self.binding(*peer).expect("peer drawn from the base itself");
            self.readbacks.iter().any(|proof| {
                proof.peer == *peer
                    && proof.native_id == binding.native_id
                    && proof.revision == binding.revision
            })
        })
    }
}

/// Scope completeness, tracked separately from every item base: only
/// a fully resolved, complete declared scope may advance its
/// watermark, and only the watermark — never a partial page, an
/// error, or a filtered list — can speak about absence in a scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopeWatermark {
    pub scope: ScopeId,
    pub epoch: ScopeEpoch,
    /// True only when the scope's inventory predicate resolved
    /// completely (every page, no degraded rows).
    pub complete: bool,
    pub covered_items: u64,
}

/// One peer's observed item: its native binding plus the observed
/// state of each catalogued field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemSnapshot {
    pub binding: NativeBinding,
    pub fields: BTreeMap<String, FieldState>,
}

/// The exact guard levels of the acceptance contract. Legacy
/// vocabulary (`CAS`, `preflight_then_verify`) is descriptive only
/// and never upgrades a level: a preflight/readback pair is not
/// serialization. Until versioned evidence proves otherwise, the
/// BWS/op/bw paths are [`GuardLevel::Unguarded`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GuardLevel {
    AtomicPrecondition,
    SerializedByContract,
    Unguarded,
}

impl GuardLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            GuardLevel::AtomicPrecondition => "atomic-precondition",
            GuardLevel::SerializedByContract => "serialized-by-contract",
            GuardLevel::Unguarded => "unguarded",
        }
    }
}

impl fmt::Display for GuardLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
