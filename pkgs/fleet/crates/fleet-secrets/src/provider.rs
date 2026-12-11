//! Provider ports for reconciliation (SEC-03 surface consumed by
//! #9159), plus the in-memory fake port every REC step tests
//! against.
//!
//! The seam this module exists to pin: **a native-safe update is
//! addressed by native ID, conditioned on the preflighted revision,
//! and guarded** ([`NativeUpdatePort`]). The legacy name-addressed
//! write shape ([`GenericPutPort`] — the shape of the existing
//! `SecretStore::write_secret` / BWS delete-and-recreate-by-name
//! path) is a *different port*. Nothing converts a generic put into
//! a native update, no adapter implements the native port on top of
//! a generic put, and the native port has no delete or create
//! method a fallback could call. A generic put therefore cannot
//! masquerade as a native-ID update — structurally, not by
//! convention.

use std::collections::BTreeMap;

use crate::SecretValue;
use crate::model::{
    FieldValue, GuardLevel, LogicalId, NativeBinding, NativeId, Observation, Revision,
};

/// Failures of a provider port. Value-free by construction, like
/// [`crate::SecretError`]: names, IDs, revisions, and status detail
/// only — never a secret value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderError {
    /// The provider could not show or reach the item.
    Inaccessible { native_id: NativeId },
    /// The outcome of the call is not known (lost/ambiguous reply).
    /// Never retry blind: reconcile by key/lookup first.
    UnknownOutcome { detail: String },
    /// The provider cannot perform this operation at all.
    Unsupported { operation: &'static str },
    /// The expected revision did not match the current revision;
    /// the write was refused before any effect.
    RevisionMismatch {
        native_id: NativeId,
        expected: Revision,
        actual: Revision,
    },
    /// The guard level cannot carry this write (e.g. an unguarded
    /// protected write with no weaker-mode approval). Refused
    /// before any provider effect.
    GuardRefused { detail: String },
    /// Any other value-free failure.
    Other { detail: String },
}

impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProviderError::Inaccessible { native_id } => {
                write!(f, "native item {} inaccessible", native_id.as_str())
            }
            ProviderError::UnknownOutcome { detail } => {
                write!(f, "provider outcome unknown: {detail}")
            }
            ProviderError::Unsupported { operation } => {
                write!(f, "provider operation unsupported: {operation}")
            }
            ProviderError::RevisionMismatch {
                native_id,
                expected,
                actual,
            } => write!(
                f,
                "revision mismatch on {}: expected {}, actual {}",
                native_id.as_str(),
                expected.as_str(),
                actual.as_str()
            ),
            ProviderError::GuardRefused { detail } => {
                write!(f, "guard refused the write: {detail}")
            }
            ProviderError::Other { detail } => write!(f, "provider error: {detail}"),
        }
    }
}

impl std::error::Error for ProviderError {}

/// One guarded native-ID update. The request names the exact
/// binding and revision preflighted, the field-catalog ID being
/// written, and the guard the write rides on. There is deliberately
/// no name/title field: an update cannot be re-addressed by name.
#[derive(Debug, Clone)]
pub struct NativeUpdateRequest {
    pub binding: NativeBinding,
    pub field_id: String,
    pub value: FieldValue,
    pub guard: GuardLevel,
}

impl NativeUpdateRequest {
    /// True when the value is protected and the request's guard
    /// level cannot carry it without a weaker-mode approval.
    pub fn guard_insufficient(&self) -> bool {
        self.value.is_protected() && !self.guard.permits_protected_write()
    }
}

/// The native-safe update port. Implementors must perform the
/// update *in place* against the exact native ID, conditioned on
/// the expected revision, and return the new revision evidence.
///
/// This trait intentionally has **no** `delete`, `create`, or
/// name-addressed method: there is no fallback path inside the port
/// for an implementation to slide into. An implementation that
/// cannot update in place returns
/// [`ProviderError::Unsupported`]; it never deletes and recreates.
pub trait NativeUpdatePort {
    /// The guard level this port can honestly claim for native
    /// updates. Defaults are not upgraded by readback: only
    /// provider evidence moves a port off
    /// [`GuardLevel::Unguarded`].
    fn guard_capability(&self) -> GuardLevel;

    /// Read one field of one native item.
    fn read_native_field(
        &self,
        native_id: &NativeId,
        field_id: &str,
    ) -> Result<Observation<FieldValue>, ProviderError>;

    /// Apply one guarded in-place update to the exact native ID in
    /// `req.binding`, conditioned on `req.binding.revision`.
    /// Returns the post-write revision. On
    /// [`ProviderError::RevisionMismatch`] or
    /// [`ProviderError::GuardRefused`] nothing was written.
    fn update_native(&self, req: &NativeUpdateRequest) -> Result<Revision, ProviderError>;
}

/// The legacy name-addressed write port: a generic put by name.
/// This is the shape existing stores expose; it carries no native
/// identity and no revision condition, and a store may implement it
/// by deleting and recreating the named record. It is *not* a
/// reconciliation port and satisfies no native-update requirement.
pub trait GenericPutPort {
    fn put_by_name(&self, name: &str, value: &SecretValue) -> Result<(), ProviderError>;
}

/// One recorded call against the fake provider, in order. The
/// contract oracle: a native update's trace contains
/// [`FakeCall::UpdateNative`] and **no** delete, create, or generic
/// put — the forbidden-call trace is the proof no fallback ran.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FakeCall {
    ReadNative {
        native_id: NativeId,
        field_id: String,
    },
    UpdateNative {
        native_id: NativeId,
        field_id: String,
    },
    GenericPut {
        name: String,
    },
    DeleteByName {
        name: String,
    },
    CreateByName {
        name: String,
    },
}

/// Bounded fault hooks for the fake port. The set is closed and
/// small on purpose: a hook either refuses the next update before
/// any effect, or makes its outcome unknown. Hooks are armed
/// one-shot and consumed by the next update call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaultHook {
    /// The next update fails with the given class before any effect.
    FailNextUpdate,
    /// The next update applies, but the caller is told the outcome
    /// is unknown (the lost-reply case; reconcile by lookup).
    UnknownOutcomeNextUpdate,
}

struct FakeItem {
    logical_id: LogicalId,
    revision: Revision,
    fields: BTreeMap<String, FieldValue>,
}

/// The in-memory fake provider. Implements the native port honestly
/// (in-place, revision-conditioned, guard-checked) and the generic
/// put port the way legacy stores behave (delete + recreate by
/// name, which mints a *new* native ID) — so tests can prove the
/// two shapes are not interchangeable.
///
/// Synthetic fixtures only: no vault, no I/O, no credentials.
pub struct FakeProvider {
    guard: GuardLevel,
    items: std::cell::RefCell<BTreeMap<NativeId, FakeItem>>,
    trace: std::cell::RefCell<Vec<FakeCall>>,
    next_native: std::cell::Cell<u64>,
    next_revision: std::cell::Cell<u64>,
    armed: std::cell::Cell<Option<FaultHook>>,
}

impl FakeProvider {
    /// A fake whose native port claims `guard` capability.
    pub fn new(guard: GuardLevel) -> FakeProvider {
        FakeProvider {
            guard,
            items: std::cell::RefCell::new(BTreeMap::new()),
            trace: std::cell::RefCell::new(Vec::new()),
            next_native: std::cell::Cell::new(1),
            next_revision: std::cell::Cell::new(1),
            armed: std::cell::Cell::new(None),
        }
    }

    fn fresh_native_id(&self) -> NativeId {
        let n = self.next_native.get();
        self.next_native.set(n + 1);
        NativeId::new(format!("fake-native-{n}"))
    }

    fn fresh_revision(&self) -> Revision {
        let n = self.next_revision.get();
        self.next_revision.set(n + 1);
        Revision::new(format!("fake-rev-{n}"))
    }

    /// Seed one item directly (fixture setup, not a provider call;
    /// not traced). Returns its binding.
    pub fn seed(&self, logical_id: LogicalId, fields: Vec<(String, FieldValue)>) -> NativeBinding {
        let native_id = self.fresh_native_id();
        let revision = self.fresh_revision();
        let item = FakeItem {
            logical_id,
            revision: revision.clone(),
            fields: fields.into_iter().collect(),
        };
        self.items.borrow_mut().insert(native_id.clone(), item);
        NativeBinding::new(native_id, revision)
    }

    /// The logical ID a native ID is bound to, if it exists.
    pub fn logical_of(&self, native_id: &NativeId) -> Option<LogicalId> {
        self.items
            .borrow()
            .get(native_id)
            .map(|item| item.logical_id.clone())
    }

    /// The current revision of a native item, if it exists.
    pub fn current_revision(&self, native_id: &NativeId) -> Option<Revision> {
        self.items
            .borrow()
            .get(native_id)
            .map(|item| item.revision.clone())
    }

    /// Every recorded call, in order.
    pub fn trace(&self) -> Vec<FakeCall> {
        self.trace.borrow().clone()
    }

    /// Arm a one-shot fault hook for the next native update.
    pub fn arm_fault(&self, hook: FaultHook) {
        self.armed.set(Some(hook));
    }
}

impl NativeUpdatePort for FakeProvider {
    fn guard_capability(&self) -> GuardLevel {
        self.guard
    }

    fn read_native_field(
        &self,
        native_id: &NativeId,
        field_id: &str,
    ) -> Result<Observation<FieldValue>, ProviderError> {
        self.trace.borrow_mut().push(FakeCall::ReadNative {
            native_id: native_id.clone(),
            field_id: field_id.to_string(),
        });
        let items = self.items.borrow();
        match items.get(native_id) {
            None => Ok(Observation::Absent),
            Some(item) => match item.fields.get(field_id) {
                None => Ok(Observation::Absent),
                Some(value) => Ok(Observation::Known(value.clone())),
            },
        }
    }

    fn update_native(&self, req: &NativeUpdateRequest) -> Result<Revision, ProviderError> {
        // Guard first: an insufficient guard refuses before any
        // provider effect and before the call is even traced as an
        // update attempt.
        if req.guard_insufficient() {
            return Err(ProviderError::GuardRefused {
                detail: format!(
                    "protected field {} under guard {}",
                    req.field_id,
                    req.guard.as_str()
                ),
            });
        }
        // The request's claimed guard may not exceed the port's
        // proven capability.
        if req.guard != GuardLevel::Unguarded && req.guard != self.guard {
            return Err(ProviderError::GuardRefused {
                detail: format!(
                    "request claims guard {} but the port proves {}",
                    req.guard.as_str(),
                    self.guard.as_str()
                ),
            });
        }
        match self.armed.get() {
            Some(FaultHook::FailNextUpdate) => {
                self.armed.set(None);
                return Err(ProviderError::Other {
                    detail: "injected fault: update failed before any effect".to_string(),
                });
            }
            Some(FaultHook::UnknownOutcomeNextUpdate) => {
                self.armed.set(None);
                // The effect applies; the reply is lost. Fall
                // through to the real update, then report unknown.
                let _ = self.apply_update(req)?;
                return Err(ProviderError::UnknownOutcome {
                    detail: "injected fault: reply lost after apply".to_string(),
                });
            }
            None => {}
        }
        self.apply_update(req)
    }
}

impl FakeProvider {
    fn apply_update(&self, req: &NativeUpdateRequest) -> Result<Revision, ProviderError> {
        let mut items = self.items.borrow_mut();
        let item = match items.get_mut(&req.binding.native_id) {
            None => {
                return Err(ProviderError::Inaccessible {
                    native_id: req.binding.native_id.clone(),
                });
            }
            Some(item) => item,
        };
        if item.revision != req.binding.revision {
            return Err(ProviderError::RevisionMismatch {
                native_id: req.binding.native_id.clone(),
                expected: req.binding.revision.clone(),
                actual: item.revision.clone(),
            });
        }
        self.trace.borrow_mut().push(FakeCall::UpdateNative {
            native_id: req.binding.native_id.clone(),
            field_id: req.field_id.clone(),
        });
        item.fields.insert(req.field_id.clone(), req.value.clone());
        item.revision = self.fresh_revision();
        Ok(item.revision.clone())
    }
}

impl GenericPutPort for FakeProvider {
    /// Legacy behaviour, faithfully hostile: a put by name deletes
    /// the named record and recreates it, minting a NEW native ID
    /// and losing every other field. This is exactly why a generic
    /// put is not a native update.
    fn put_by_name(&self, name: &str, value: &SecretValue) -> Result<(), ProviderError> {
        self.trace.borrow_mut().push(FakeCall::DeleteByName {
            name: name.to_string(),
        });
        self.trace.borrow_mut().push(FakeCall::CreateByName {
            name: name.to_string(),
        });
        self.trace.borrow_mut().push(FakeCall::GenericPut {
            name: name.to_string(),
        });
        // Remove any item whose logical name matches, then create a
        // fresh native item holding only this one field.
        let doomed: Vec<NativeId> = {
            let items = self.items.borrow();
            items
                .iter()
                .filter(|(_, item)| item.logical_id.as_str() == name)
                .map(|(id, _)| id.clone())
                .collect()
        };
        {
            let mut items = self.items.borrow_mut();
            for id in doomed {
                items.remove(&id);
            }
        }
        let mut fields = BTreeMap::new();
        fields.insert(
            "value".to_string(),
            FieldValue::Present(SecretValue::from_resolved(value.expose().to_string())),
        );
        self.seed(LogicalId::new(name), fields.into_iter().collect());
        Ok(())
    }
}
