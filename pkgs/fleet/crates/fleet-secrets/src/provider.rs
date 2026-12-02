//! Native-ID-safe provider port (SEC-03), owned by REC step 1
//! (#18363) and coordinated with #9158, plus the in-memory fake every
//! reconciliation slice tests against.
//!
//! The port's defining property is what it does NOT have: there is
//! no delete operation and no name/title-addressed write anywhere in
//! [`NativeProvider`]. The existing `SecretStore::write_secret` /
//! `dual_put` paths and the BWS delete/recreate-by-name store are
//! therefore not implementors of this port and cannot be adapted
//! into one — a generic put can never masquerade as a native-ID
//! update. Real adapters stay unsupported/unguarded until versioned
//! evidence (#9158) proves their exact primitives.

use std::collections::BTreeMap;
use std::fmt;

use crate::model::{
    FieldState, GuardLevel, ItemSnapshot, NativeBinding, Peer, Revision,
};

/// Why a provider call did not produce an observation or an effect.
/// Each variant maps to a hold, never to an inferred absence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProviderError {
    /// The provider could not be reached or the row was filtered by
    /// ACL/visibility: the item's state is inaccessible, not absent.
    Inaccessible,
    /// The outcome of the call is not known (lost reply, timeout
    /// after dispatch). Retrying blindly is forbidden; the outcome
    /// must be reconciled by lookup first.
    UnknownOutcome,
    /// This provider does not implement the requested primitive.
    Unsupported,
    /// A precondition (expected revision / guard) did not hold.
    PreconditionFailed,
    /// Any other failure, described without secret material.
    Failed(String),
}

impl fmt::Display for ProviderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProviderError::Inaccessible => f.write_str("provider inaccessible"),
            ProviderError::UnknownOutcome => f.write_str("provider outcome unknown"),
            ProviderError::Unsupported => f.write_str("provider primitive unsupported"),
            ProviderError::PreconditionFailed => f.write_str("provider precondition failed"),
            ProviderError::Failed(msg) => write!(f, "provider failed: {msg}"),
        }
    }
}

impl std::error::Error for ProviderError {}

/// One recorded call against a provider, in order. The trace is the
/// forbidden-call oracle for the contract tests: a native update
/// that fell back to delete/create would have to appear here as a
/// `Create` after the item already existed — and there is no
/// `Delete` variant to hide behind at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Call {
    Observe { native_id: String },
    Create { title: String },
    NativeUpdate { native_id: String },
}

/// The native-ID-safe provider port. Implementors address existing
/// items only by native ID, state the revision they precondition
/// on, and report their true [`GuardLevel`].
pub trait NativeProvider {
    fn peer(&self) -> Peer;

    /// The guard this provider can actually honour for native
    /// updates. Defaults to the honest floor: unguarded.
    fn guard_level(&self) -> GuardLevel {
        GuardLevel::Unguarded
    }

    /// Observe one item by native ID.
    fn observe(&mut self, native_id: &str) -> Result<ItemSnapshot, ProviderError>;

    /// Create a genuinely new item (additive only; never an upsert
    /// by title) and return its fresh native binding.
    fn create(
        &mut self,
        title: &str,
        fields: BTreeMap<String, FieldState>,
    ) -> Result<NativeBinding, ProviderError>;

    /// Update an existing item in place, addressed by native ID and
    /// preconditioned on the expected revision. The native ID after
    /// a successful update is the native ID before it — an
    /// implementation that deletes and recreates by name cannot
    /// satisfy this signature honestly, because it could not return
    /// the same binding.
    fn native_update(
        &mut self,
        binding: &NativeBinding,
        expected_revision: &Revision,
        fields: BTreeMap<String, FieldState>,
    ) -> Result<Revision, ProviderError>;
}

/// In-memory fake provider: the only provider the reconciliation
/// slices test against. Synthetic values only; no vault, no network,
/// no credentials. Records an exact call trace and can be told to
/// fail observes (degraded provider) without changing its contents.
#[derive(Clone, Debug)]
pub struct FakeProvider {
    peer: Peer,
    guard: GuardLevel,
    items: BTreeMap<String, ItemSnapshot>,
    next_id: u64,
    next_revision: u64,
    trace: Vec<Call>,
    observe_inaccessible: bool,
}

impl FakeProvider {
    pub fn new(peer: Peer) -> Self {
        FakeProvider {
            peer,
            guard: GuardLevel::Unguarded,
            items: BTreeMap::new(),
            next_id: 1,
            next_revision: 1,
            trace: Vec::new(),
            observe_inaccessible: false,
        }
    }

    pub fn with_guard(mut self, guard: GuardLevel) -> Self {
        self.guard = guard;
        self
    }

    /// Simulate a degraded/filtered provider: observes report
    /// inaccessible while the stored items are untouched.
    pub fn set_observe_inaccessible(&mut self, inaccessible: bool) {
        self.observe_inaccessible = inaccessible;
    }

    pub fn trace(&self) -> &[Call] {
        &self.trace
    }

    pub fn item_count(&self) -> usize {
        self.items.len()
    }

    fn fresh_revision(&mut self) -> Revision {
        let revision = Revision(format!("rev-{}", self.next_revision));
        self.next_revision += 1;
        revision
    }
}

impl NativeProvider for FakeProvider {
    fn peer(&self) -> Peer {
        self.peer
    }

    fn guard_level(&self) -> GuardLevel {
        self.guard
    }

    fn observe(&mut self, native_id: &str) -> Result<ItemSnapshot, ProviderError> {
        self.trace.push(Call::Observe {
            native_id: native_id.to_string(),
        });
        if self.observe_inaccessible {
            return Err(ProviderError::Inaccessible);
        }
        self.items
            .get(native_id)
            .cloned()
            .ok_or(ProviderError::Inaccessible)
    }

    fn create(
        &mut self,
        title: &str,
        fields: BTreeMap<String, FieldState>,
    ) -> Result<NativeBinding, ProviderError> {
        self.trace.push(Call::Create {
            title: title.to_string(),
        });
        let native_id = format!("{}-native-{}", self.peer.as_str(), self.next_id);
        self.next_id += 1;
        let binding = NativeBinding {
            peer: self.peer,
            native_id: native_id.clone(),
            revision: self.fresh_revision(),
        };
        self.items.insert(
            native_id,
            ItemSnapshot {
                binding: binding.clone(),
                fields,
            },
        );
        Ok(binding)
    }

    fn native_update(
        &mut self,
        binding: &NativeBinding,
        expected_revision: &Revision,
        fields: BTreeMap<String, FieldState>,
    ) -> Result<Revision, ProviderError> {
        self.trace.push(Call::NativeUpdate {
            native_id: binding.native_id.clone(),
        });
        let item = self
            .items
            .get_mut(&binding.native_id)
            .ok_or(ProviderError::Inaccessible)?;
        if item.binding.revision != *expected_revision {
            return Err(ProviderError::PreconditionFailed);
        }
        // In place: same native ID, fields replaced per the caller's
        // fieldwise plan, revision advances.
        item.fields = fields;
        item.binding.revision = self.fresh_revision();
        Ok(item.binding.revision.clone())
    }
}
