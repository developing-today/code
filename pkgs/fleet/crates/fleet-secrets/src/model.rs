//! Canonical reconciliation model types (SEC-02/SEC-03 surface
//! consumed by the fleet-ca reconciliation programme, #9159).
//!
//! These are the *only* canonical identity/state types for
//! reconciliation. `crate::reconcile::contract` re-exports them; it
//! does not define a competing model. Later REC steps consume these
//! types exactly as pinned here; changing them is a separate
//! prerequisite patch, never a parallel edit (plan:
//! `planning/plans/fleet-reconciliation-9159.md`, step 1).
//!
//! Identity discipline: a *logical* item ID, a provider *native* ID,
//! and a *scope* identity are three different types. None converts
//! into another implicitly, so an item base can never be confused
//! with a scope watermark and a name can never stand in for a native
//! binding.
//!
//! State discipline (acceptance contract, shared interfaces):
//! `Observation<T> = Known(T) | Absent | Inaccessible | Unknown |
//! Unsupported`. A known typed null and a known empty value are
//! `Known` — they are not `Absent`. An inaccessible field is not a
//! missing field. No timestamp anywhere in this module selects a
//! winner between divergent values.

use crate::SecretValue;

/// The logical identity of a reconciled item, stable across
/// providers. Distinct from [`NativeId`] and from any scope type.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LogicalId(String);

impl LogicalId {
    pub fn new(id: impl Into<String>) -> LogicalId {
        LogicalId(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A provider-native identity: the exact ID a provider assigned to
/// one stored item. Native-safe updates address this ID and nothing
/// else; a name or title is never a native identity.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NativeId(String);

impl NativeId {
    pub fn new(id: impl Into<String>) -> NativeId {
        NativeId(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// An opaque provider revision token for one native item. A guarded
/// update names the revision it preflighted; a mismatch refuses.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Revision(String);

impl Revision {
    pub fn new(rev: impl Into<String>) -> Revision {
        Revision(rev.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The identity of one declared reconciliation scope. Separate from
/// item identity by construction: a scope watermark can never be
/// used where an item base is required, or vice versa.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ScopeId(String);

impl ScopeId {
    pub fn new(id: impl Into<String>) -> ScopeId {
        ScopeId(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The epoch of a scope's membership/completeness generation.
/// Advances only when the whole declared scope is re-established;
/// never derived from an item's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ScopeEpoch(pub u64);

/// The version of the field mapping both peers agreed to. Plans and
/// bases bind it; a mapping mismatch is a hold, not a conversion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MappingVersion(pub u32);

/// The version of the reconciliation policy a plan/base was made
/// under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PolicyVersion(pub u32);

/// A typed field value. `Null` and `Empty` are real, known values —
/// observably different from the field being absent, which is an
/// [`Observation`] state, not a `FieldValue`.
pub enum FieldValue {
    /// The field is present with a typed null.
    Null,
    /// The field is present with an empty value.
    Empty,
    /// The field is present with a secret-bearing value. The value
    /// sits behind [`SecretValue`], whose `Debug` is redacted.
    Present(SecretValue),
}

impl FieldValue {
    /// The stable golden tag for this state, used by contract
    /// goldens: exactly `null`, `empty`, or `present`.
    pub fn tag(&self) -> &'static str {
        match self {
            FieldValue::Null => "null",
            FieldValue::Empty => "empty",
            FieldValue::Present(_) => "present",
        }
    }

    /// True when this value is secret-bearing (protected). Guard
    /// rules key on this, never on the field's name.
    pub fn is_protected(&self) -> bool {
        matches!(self, FieldValue::Present(_))
    }
}

impl std::fmt::Debug for FieldValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FieldValue::Null => f.write_str("FieldValue::Null"),
            FieldValue::Empty => f.write_str("FieldValue::Empty"),
            // SecretValue's Debug is redacted; never print the value.
            FieldValue::Present(v) => write!(f, "FieldValue::Present({v:?})"),
        }
    }
}

impl Clone for FieldValue {
    fn clone(&self) -> FieldValue {
        match self {
            FieldValue::Null => FieldValue::Null,
            FieldValue::Empty => FieldValue::Empty,
            FieldValue::Present(v) => {
                FieldValue::Present(SecretValue::from_resolved(v.expose().to_string()))
            }
        }
    }
}

impl PartialEq for FieldValue {
    fn eq(&self, other: &FieldValue) -> bool {
        match (self, other) {
            (FieldValue::Null, FieldValue::Null) => true,
            (FieldValue::Empty, FieldValue::Empty) => true,
            (FieldValue::Present(a), FieldValue::Present(b)) => a.expose() == b.expose(),
            _ => false,
        }
    }
}

impl Eq for FieldValue {}

/// One observation of a value or field on one peer. The five states
/// are the whole contract: callers must handle `Inaccessible`,
/// `Unknown`, and `Unsupported` explicitly; none of them may be
/// collapsed into `Absent` (absence is the only state that can even
/// begin a deletion discussion, and it is never by itself deletion
/// authority).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Observation<T> {
    /// The peer answered and the value is known (including typed
    /// null and empty values, when `T` is [`FieldValue`]).
    Known(T),
    /// The peer answered completely: the item/field is not there.
    Absent,
    /// The peer could not show it (permissions/ACL filtering). Not
    /// evidence of absence.
    Inaccessible,
    /// No definitive answer (transport, ambiguous reply). Not
    /// evidence of anything except that the outcome is unknown.
    Unknown,
    /// The peer cannot represent or report this at all.
    Unsupported,
}

impl<T> Observation<T> {
    /// The stable golden tag: exactly `known`, `absent`,
    /// `inaccessible`, `unknown`, or `unsupported`.
    pub fn tag(&self) -> &'static str {
        match self {
            Observation::Known(_) => "known",
            Observation::Absent => "absent",
            Observation::Inaccessible => "inaccessible",
            Observation::Unknown => "unknown",
            Observation::Unsupported => "unsupported",
        }
    }

    pub fn is_known(&self) -> bool {
        matches!(self, Observation::Known(_))
    }

    /// Map the known payload, preserving the observation state.
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Observation<U> {
        match self {
            Observation::Known(v) => Observation::Known(f(v)),
            Observation::Absent => Observation::Absent,
            Observation::Inaccessible => Observation::Inaccessible,
            Observation::Unknown => Observation::Unknown,
            Observation::Unsupported => Observation::Unsupported,
        }
    }
}

/// A native binding: the exact native ID plus the revision evidence
/// observed with it. Updates and readbacks bind to this pair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeBinding {
    pub native_id: NativeId,
    pub revision: Revision,
}

impl NativeBinding {
    pub fn new(native_id: NativeId, revision: Revision) -> NativeBinding {
        NativeBinding {
            native_id,
            revision,
        }
    }
}

/// How a native update is guarded. Exactly three levels exist
/// (acceptance contract): the legacy vocabulary
/// `CAS|preflight_then_verify|unsupported` is descriptive only and
/// is *not* a guard level — preflight/readback never upgrades a
/// provider to `SerializedByContract`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GuardLevel {
    /// The provider enforces the expected revision atomically with
    /// the write.
    AtomicPrecondition,
    /// The provider's contract serializes writers for the exact
    /// operation (proven by documentation plus isolated evidence,
    /// never assumed).
    SerializedByContract,
    /// No guard: a write can race an unseen edit. The default for
    /// real providers (BWS/op/bw) until evidence proves otherwise.
    Unguarded,
}

impl GuardLevel {
    /// The stable golden string: exactly `atomic-precondition`,
    /// `serialized-by-contract`, or `unguarded`.
    pub fn as_str(&self) -> &'static str {
        match self {
            GuardLevel::AtomicPrecondition => "atomic-precondition",
            GuardLevel::SerializedByContract => "serialized-by-contract",
            GuardLevel::Unguarded => "unguarded",
        }
    }

    /// True when this level may carry a protected write without a
    /// separate named weaker-mode approval.
    pub fn permits_protected_write(&self) -> bool {
        matches!(
            self,
            GuardLevel::AtomicPrecondition | GuardLevel::SerializedByContract
        )
    }
}
