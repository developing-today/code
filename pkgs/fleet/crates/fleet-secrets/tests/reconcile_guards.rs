//! REC-03 guard, idempotency and ambiguous-receipt ledger tests
//! (issue #18364, plan step 4).
//!
//! Oracles, per the plan: the conditional fake's exact revision
//! predicate and request trace (step-1 `FakeProvider`), and the key
//! lookup outcome table (explicit golden rows below, plus an
//! independent simulated create provider that counts real effects).
//!
//! Red state before this slice: `reconcile::guards` was an inert
//! placeholder exporting only `OWNING_STEP`, so this file did not
//! compile. Synthetic values only; no vault, no I/O.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};

use fleet_secrets::SecretValue;
use fleet_secrets::model::{
    FieldValue, GuardLevel, LogicalId, MappingVersion, NativeBinding, NativeId, PolicyVersion,
    Revision, ScopeEpoch,
};
use fleet_secrets::provider::{
    FakeCall, FakeProvider, FaultHook, NativeUpdatePort, NativeUpdateRequest,
};
use fleet_secrets::reconcile::contract::{Plan, PlanApproval, PlannedEffect, ReceiptOutcome};
use fleet_secrets::reconcile::guards::{
    AcknowledgedRisk, BeginDecision, DedupKind, FinalityProof, GuardDecision, GuardEvidence,
    HoldReason, LedgerError, LedgerState, LookupCapabilities, LookupKind, LookupResult,
    OperationKey, ReceiptLedger, RefreshedPeer, Resolution, RetryBasis, ReviewReason,
    WeakerModeApproval, WriteOutcome, apply_guarded_update, classify, effective_guard, guard_check,
};
use proptest::prelude::*;

const UPDATE_OP: &str = "update-native-field";

fn present(value: &str) -> FieldValue {
    FieldValue::Present(SecretValue::from_resolved(value.to_string()))
}

fn item() -> LogicalId {
    LogicalId::new("item.alpha")
}

fn seeded(guard: GuardLevel) -> (FakeProvider, NativeBinding) {
    let provider = FakeProvider::new(guard);
    let binding = provider.seed(
        item(),
        vec![
            ("password".to_string(), present("fixture-old")),
            ("notes".to_string(), FieldValue::Empty),
        ],
    );
    (provider, binding)
}

fn plan_for(binding: &NativeBinding, field: &str) -> Plan {
    Plan::new(
        "plan-1",
        item(),
        vec![PlannedEffect::UpdateNativeField {
            binding: binding.clone(),
            field_id: field.to_string(),
        }],
        vec![field.to_string()],
        vec![],
        1,
        10,
        ScopeEpoch(1),
        MappingVersion(1),
        PolicyVersion(1),
    )
}

fn approve(plan: &Plan) -> PlanApproval {
    PlanApproval {
        plan_id: plan.plan_id().to_string(),
        plan_digest: plan.digest(),
        approver: "reviewer".to_string(),
    }
}

fn atomic_evidence() -> Vec<GuardEvidence> {
    vec![GuardEvidence::ProviderPrimitive {
        level: GuardLevel::AtomicPrecondition,
        operation: UPDATE_OP.to_string(),
        evidence_version: 1,
    }]
}

/// Another writer outside Fleet edits the item through the port.
fn external_edit(provider: &FakeProvider, binding: &NativeBinding, field: &str) -> Revision {
    // An unguarded port refuses protected writes from anyone, so the
    // external writer there changes the field to a typed empty.
    let value = if provider.guard_capability().permits_protected_write() {
        present("external-edit")
    } else {
        FieldValue::Empty
    };
    provider
        .update_native(&NativeUpdateRequest {
            binding: binding.clone(),
            field_id: field.to_string(),
            value,
            guard: provider.guard_capability(),
        })
        .expect("external edit lands")
}

fn our_updates(trace: &[FakeCall]) -> usize {
    trace
        .iter()
        .filter(|call| matches!(call, FakeCall::UpdateNative { .. }))
        .count()
}

fn no_fallback(trace: &[FakeCall]) -> bool {
    !trace.iter().any(|call| {
        matches!(
            call,
            FakeCall::GenericPut { .. }
                | FakeCall::DeleteByName { .. }
                | FakeCall::CreateByName { .. }
        )
    })
}

/// FI08 / P04: preflight, then an external edit, then apply.
/// Under a proven atomic precondition the stale write is rejected
/// by the provider (or caught on refresh); under the default
/// unguarded port a Fleet lease and readback do not serialize the
/// writer, so the write refuses before any provider call.
#[test]
fn external_edit_after_preflight_is_not_serialized() {
    // Atomic precondition, edit caught on refresh.
    let (provider, preflight) = seeded(GuardLevel::AtomicPrecondition);
    let plan = plan_for(&preflight, "password");
    let guard = effective_guard(provider.guard_capability(), UPDATE_OP, &atomic_evidence());
    assert_eq!(guard, GuardLevel::AtomicPrecondition);
    let edited = external_edit(&provider, &preflight, "password");
    let decision = guard_check(
        &plan,
        &approve(&plan),
        &[RefreshedPeer {
            preflight: preflight.clone(),
            refreshed: edited.clone(),
        }],
        guard,
        None,
    );
    assert_eq!(
        decision,
        GuardDecision::Conflict {
            native_id: preflight.native_id.clone(),
            expected: preflight.revision.clone(),
            actual: edited.clone(),
        }
    );
    let outcome = apply_guarded_update(
        &provider,
        &decision,
        &preflight,
        "password",
        present("ours"),
    );
    assert!(matches!(outcome, WriteOutcome::Conflict { .. }));
    assert_eq!(
        our_updates(&provider.trace()),
        1,
        "only the external edit landed"
    );

    // Atomic precondition, edit lands after refresh: the provider's
    // exact revision predicate rejects the stale write.
    let (provider, preflight) = seeded(GuardLevel::AtomicPrecondition);
    let plan = plan_for(&preflight, "password");
    let decision = guard_check(
        &plan,
        &approve(&plan),
        &[RefreshedPeer {
            preflight: preflight.clone(),
            refreshed: preflight.revision.clone(),
        }],
        GuardLevel::AtomicPrecondition,
        None,
    );
    assert_eq!(
        decision,
        GuardDecision::GuardedReady {
            level: GuardLevel::AtomicPrecondition
        }
    );
    let edited = external_edit(&provider, &preflight, "password");
    let outcome = apply_guarded_update(
        &provider,
        &decision,
        &preflight,
        "password",
        present("ours"),
    );
    assert_eq!(
        outcome,
        WriteOutcome::Conflict {
            native_id: preflight.native_id.clone(),
            expected: preflight.revision.clone(),
            actual: edited.clone(),
        }
    );
    assert_eq!(our_updates(&provider.trace()), 1);
    assert_eq!(
        provider.read_native_field(&preflight.native_id, "password"),
        Ok(fleet_secrets::model::Observation::Known(present(
            "external-edit"
        ))),
        "the external edit survives"
    );
    assert_eq!(
        provider.current_revision(&preflight.native_id),
        Some(edited)
    );

    // Default unguarded port: a Fleet lease and a readback are
    // offered and do not count.
    let (provider, preflight) = seeded(GuardLevel::Unguarded);
    let plan = plan_for(&preflight, "password");
    let evidence = vec![
        GuardEvidence::FleetLease {
            holder: "fleet-run-1".to_string(),
        },
        GuardEvidence::Readback {
            native_id: preflight.native_id.clone(),
        },
    ];
    let guard = effective_guard(provider.guard_capability(), UPDATE_OP, &evidence);
    assert_eq!(guard, GuardLevel::Unguarded);
    let decision = guard_check(
        &plan,
        &approve(&plan),
        &[RefreshedPeer {
            preflight: preflight.clone(),
            refreshed: preflight.revision.clone(),
        }],
        guard,
        None,
    );
    assert_eq!(
        decision,
        GuardDecision::NeedsReview {
            reason: ReviewReason::UnguardedWithoutWeakerApproval
        }
    );
    let _edited = external_edit(&provider, &preflight, "password");
    let outcome = apply_guarded_update(
        &provider,
        &decision,
        &preflight,
        "password",
        present("ours"),
    );
    assert!(matches!(outcome, WriteOutcome::Refused { .. }));
    let trace = provider.trace();
    assert_eq!(
        our_updates(&trace),
        1,
        "no write of ours reached the provider"
    );
    assert!(no_fallback(&trace));
}

#[test]
fn fleet_lease_and_readback_never_upgrade_guard() {
    let lease = GuardEvidence::FleetLease {
        holder: "fleet".to_string(),
    };
    let readback = GuardEvidence::Readback {
        native_id: NativeId::new("n1"),
    };
    let claim = GuardLevel::AtomicPrecondition;
    assert_eq!(
        effective_guard(claim, UPDATE_OP, &[]),
        GuardLevel::Unguarded
    );
    assert_eq!(
        effective_guard(claim, UPDATE_OP, &[lease.clone(), readback.clone()]),
        GuardLevel::Unguarded
    );
    let other_op = GuardEvidence::ProviderPrimitive {
        level: claim,
        operation: "retire-in-place".to_string(),
        evidence_version: 1,
    };
    assert_eq!(
        effective_guard(claim, UPDATE_OP, &[other_op]),
        GuardLevel::Unguarded
    );
    let unversioned = GuardEvidence::ProviderPrimitive {
        level: claim,
        operation: UPDATE_OP.to_string(),
        evidence_version: 0,
    };
    assert_eq!(
        effective_guard(claim, UPDATE_OP, &[unversioned]),
        GuardLevel::Unguarded
    );
    let other_level = GuardEvidence::ProviderPrimitive {
        level: GuardLevel::SerializedByContract,
        operation: UPDATE_OP.to_string(),
        evidence_version: 1,
    };
    assert_eq!(
        effective_guard(claim, UPDATE_OP, &[other_level]),
        GuardLevel::Unguarded
    );
    // Evidence never lifts a port above its own claim.
    assert_eq!(
        effective_guard(GuardLevel::Unguarded, UPDATE_OP, &atomic_evidence()),
        GuardLevel::Unguarded
    );
    assert_eq!(
        effective_guard(claim, UPDATE_OP, &atomic_evidence()),
        GuardLevel::AtomicPrecondition
    );
}

#[test]
fn approval_drift_needs_review_before_any_call() {
    let (provider, preflight) = seeded(GuardLevel::AtomicPrecondition);
    let plan = plan_for(&preflight, "password");
    let mut approval = approve(&plan);
    approval.plan_digest = "0".repeat(64);
    let decision = guard_check(
        &plan,
        &approval,
        &[RefreshedPeer {
            preflight: preflight.clone(),
            refreshed: preflight.revision.clone(),
        }],
        GuardLevel::AtomicPrecondition,
        None,
    );
    assert_eq!(
        decision,
        GuardDecision::NeedsReview {
            reason: ReviewReason::ApprovalDrift
        }
    );
    let outcome = apply_guarded_update(
        &provider,
        &decision,
        &preflight,
        "password",
        present("ours"),
    );
    assert!(matches!(outcome, WriteOutcome::Refused { .. }));
    assert!(provider.trace().is_empty());
}

#[test]
fn weaker_mode_requires_named_approval_and_never_claims_recovery() {
    let (provider, preflight) = seeded(GuardLevel::Unguarded);
    let plan = plan_for(&preflight, "notes");
    let peers = [RefreshedPeer {
        preflight: preflight.clone(),
        refreshed: preflight.revision.clone(),
    }];
    let mut weaker = WeakerModeApproval {
        plan_id: plan.plan_id().to_string(),
        plan_digest: "f".repeat(64),
        policy_name: "weaker-unguarded-notes".to_string(),
        approver: "reviewer".to_string(),
        risk: AcknowledgedRisk::PossibleLostUpdate,
    };
    assert_eq!(
        guard_check(
            &plan,
            &approve(&plan),
            &peers,
            GuardLevel::Unguarded,
            Some(&weaker)
        ),
        GuardDecision::NeedsReview {
            reason: ReviewReason::WeakerApprovalDoesNotBind
        }
    );
    weaker.plan_digest = plan.digest();
    let unnamed = WeakerModeApproval {
        policy_name: "  ".to_string(),
        ..weaker.clone()
    };
    assert_eq!(
        guard_check(
            &plan,
            &approve(&plan),
            &peers,
            GuardLevel::Unguarded,
            Some(&unnamed)
        ),
        GuardDecision::NeedsReview {
            reason: ReviewReason::WeakerApprovalDoesNotBind
        }
    );
    let decision = guard_check(
        &plan,
        &approve(&plan),
        &peers,
        GuardLevel::Unguarded,
        Some(&weaker),
    );
    let receipt = match &decision {
        GuardDecision::WeakerModeReady { receipt } => receipt.clone(),
        other => panic!("expected weaker mode, got {other:?}"),
    };
    assert!(!receipt.recovers_unseen_edit());
    assert!(receipt.risk.statement().contains("cannot be recovered"));
    assert_eq!(receipt.policy_name, "weaker-unguarded-notes");

    // A non-protected field may go under weaker mode; the ledger
    // keeps the residual-risk receipt with the effect.
    let mut ledger = ReceiptLedger::new();
    let key = OperationKey::for_effect(&item(), &plan.effects()[0]);
    assert_eq!(ledger.begin(&key), BeginDecision::Proceed);
    let outcome = apply_guarded_update(&provider, &decision, &preflight, "notes", FieldValue::Null);
    assert!(matches!(outcome, WriteOutcome::Accepted { .. }));
    ledger.record(&key, &outcome, &decision).unwrap();
    assert_eq!(
        ledger.entry(&key).unwrap().residual_risk.as_ref(),
        Some(&receipt)
    );

    // A protected value is still refused by the port under weaker
    // mode, before any effect.
    let (provider, preflight) = seeded(GuardLevel::Unguarded);
    let outcome = apply_guarded_update(
        &provider,
        &decision,
        &preflight,
        "password",
        present("ours"),
    );
    assert!(matches!(outcome, WriteOutcome::Refused { .. }));
    assert_eq!(our_updates(&provider.trace()), 0);
}

#[test]
fn lost_update_reply_reconciles_by_lookup_not_retry() {
    let (provider, preflight) = seeded(GuardLevel::AtomicPrecondition);
    let plan = plan_for(&preflight, "password");
    let key = OperationKey::for_effect(&item(), &plan.effects()[0]);
    let decision = GuardDecision::GuardedReady {
        level: GuardLevel::AtomicPrecondition,
    };
    let mut ledger = ReceiptLedger::new();
    assert_eq!(ledger.begin(&key), BeginDecision::Proceed);
    provider.arm_fault(FaultHook::UnknownOutcomeNextUpdate);
    let outcome = apply_guarded_update(
        &provider,
        &decision,
        &preflight,
        "password",
        present("ours"),
    );
    assert!(matches!(outcome, WriteOutcome::UnknownOutcome { .. }));
    ledger.record(&key, &outcome, &decision).unwrap();
    assert_eq!(ledger.begin(&key), BeginDecision::MustReconcile);

    // Lookup by exact native ID: the revision moved and the field
    // holds our value, so the update landed.
    let current = provider.current_revision(&preflight.native_id).unwrap();
    assert_ne!(current, preflight.revision);
    assert_eq!(
        provider.read_native_field(&preflight.native_id, "password"),
        Ok(fleet_secrets::model::Observation::Known(present("ours")))
    );
    let landed = NativeBinding::new(preflight.native_id.clone(), current);
    let caps = LookupCapabilities {
        lookup: LookupKind::Authoritative,
        dedup: DedupKind::None,
    };
    let resolution = ledger
        .reconcile(&key, caps, &LookupResult::Found(landed.clone()), None)
        .unwrap();
    assert!(matches!(resolution, Resolution::Recovered(_)));
    match ledger.begin(&key) {
        BeginDecision::AlreadyEffective(receipt) => {
            assert_eq!(receipt.outcome, ReceiptOutcome::Accepted);
            assert_eq!(receipt.binding, Some(landed.clone()));
            assert_eq!(receipt.operation_id, key.as_str());
        }
        other => panic!("expected already effective, got {other:?}"),
    }
    ledger.record_verified(&key, landed).unwrap();
    assert!(matches!(
        ledger.begin(&key),
        BeginDecision::AlreadyEffective(_)
    ));
    assert_eq!(
        our_updates(&provider.trace()),
        1,
        "exactly one update ever sent"
    );
    assert_eq!(
        ledger.reconcile(&key, caps, &LookupResult::NotFound, None),
        Err(LedgerError::NotUnknown)
    );
}

#[test]
fn crash_after_intent_is_unknown_after_restart() {
    let key = OperationKey::for_effect(
        &item(),
        &PlannedEffect::CreateCounterpart { logical_id: item() },
    );
    let mut ledger = ReceiptLedger::new();
    assert_eq!(ledger.begin(&key), BeginDecision::Proceed);
    // Crash here: the request may or may not have gone out.
    let mut restarted = ReceiptLedger::restore(ledger.snapshot());
    assert_eq!(restarted.begin(&key), BeginDecision::MustReconcile);
    assert_eq!(restarted.begin(&key), BeginDecision::MustReconcile);
    assert_eq!(
        restarted.record_accepted(&key, None),
        Err(LedgerError::NoOpenIntent)
    );
    assert_eq!(
        restarted.reconcile(
            &OperationKey::for_effect(
                &LogicalId::new("other"),
                &PlannedEffect::CreateCounterpart {
                    logical_id: LogicalId::new("other")
                }
            ),
            LookupCapabilities::default(),
            &LookupResult::NotFound,
            None
        ),
        Err(LedgerError::UnknownKey)
    );
    assert_eq!(LedgerError::NoOpenIntent.code(), "no_open_intent");
}

#[test]
fn operation_keys_are_deterministic_and_distinct() {
    let binding = NativeBinding::new(NativeId::new("n1"), Revision::new("r1"));
    let update = PlannedEffect::UpdateNativeField {
        binding: binding.clone(),
        field_id: "password".to_string(),
    };
    let key = OperationKey::for_effect(&item(), &update);
    assert_eq!(key, OperationKey::for_effect(&item(), &update.clone()));
    assert_eq!(key.as_str().len(), 64);
    let effects = vec![
        update,
        PlannedEffect::UpdateNativeField {
            binding: NativeBinding::new(NativeId::new("n1"), Revision::new("r2")),
            field_id: "password".to_string(),
        },
        PlannedEffect::UpdateNativeField {
            binding: binding.clone(),
            field_id: "notes".to_string(),
        },
        PlannedEffect::RetireInPlace { binding },
        PlannedEffect::CreateCounterpart { logical_id: item() },
        PlannedEffect::BackfillHistory {
            logical_id: item(),
            destination: "bws".to_string(),
        },
        PlannedEffect::BackfillHistory {
            logical_id: item(),
            destination: "op".to_string(),
        },
    ];
    let keys: BTreeSet<OperationKey> = effects
        .iter()
        .map(|effect| OperationKey::for_effect(&item(), effect))
        .collect();
    assert_eq!(keys.len(), effects.len());
}

// ---------------------------------------------------------------
// Key lookup outcome table
// ---------------------------------------------------------------

fn caps(lookup: LookupKind, dedup: DedupKind) -> LookupCapabilities {
    LookupCapabilities { lookup, dedup }
}

/// Golden rows of the T17 table, written out by hand.
#[test]
fn key_lookup_outcome_table_golden_rows() {
    let key = OperationKey::for_effect(
        &item(),
        &PlannedEffect::CreateCounterpart { logical_id: item() },
    );
    let proof = FinalityProof { key: key.clone() };
    let wrong_proof = FinalityProof {
        key: OperationKey::for_effect(
            &LogicalId::new("other"),
            &PlannedEffect::CreateCounterpart {
                logical_id: LogicalId::new("other"),
            },
        ),
    };
    let found = LookupResult::Found(NativeBinding::new(NativeId::new("n9"), Revision::new("r9")));
    use DedupKind::{AtomicByKey, None as NoDedup};
    use LookupKind::{Authoritative, EventuallyConsistent, None as NoLookup};
    let held = |reason| Resolution::Held(reason);
    let retry = |basis| Resolution::RetryPermitted(basis);
    let rows: Vec<(
        LookupCapabilities,
        LookupResult,
        Option<&FinalityProof>,
        Resolution,
    )> = vec![
        (
            caps(NoLookup, NoDedup),
            LookupResult::Unsupported,
            None,
            held(HoldReason::NoLookupPrimitive),
        ),
        (
            caps(NoLookup, NoDedup),
            LookupResult::NotFound,
            Some(&proof),
            held(HoldReason::NoLookupPrimitive),
        ),
        (
            caps(NoLookup, AtomicByKey),
            LookupResult::Unsupported,
            None,
            retry(RetryBasis::AtomicDedupByKey),
        ),
        (
            caps(EventuallyConsistent, NoDedup),
            LookupResult::NotFound,
            None,
            held(HoldReason::NegativeLookupNotFinal),
        ),
        (
            caps(EventuallyConsistent, NoDedup),
            LookupResult::NotFound,
            Some(&proof),
            held(HoldReason::NegativeLookupNotFinal),
        ),
        (
            caps(EventuallyConsistent, AtomicByKey),
            LookupResult::NotFound,
            None,
            retry(RetryBasis::AtomicDedupByKey),
        ),
        (
            caps(Authoritative, NoDedup),
            LookupResult::NotFound,
            None,
            held(HoldReason::NoFinalityProof),
        ),
        (
            caps(Authoritative, NoDedup),
            LookupResult::NotFound,
            Some(&wrong_proof),
            held(HoldReason::NoFinalityProof),
        ),
        (
            caps(Authoritative, NoDedup),
            LookupResult::NotFound,
            Some(&proof),
            retry(RetryBasis::FinalityAndAuthoritativeAbsence),
        ),
        (
            caps(Authoritative, NoDedup),
            LookupResult::Unavailable,
            Some(&proof),
            held(HoldReason::LookupUnavailable),
        ),
        (
            caps(Authoritative, AtomicByKey),
            LookupResult::Unavailable,
            None,
            retry(RetryBasis::AtomicDedupByKey),
        ),
    ];
    for (row_caps, lookup, finality, expected) in rows {
        assert_eq!(
            classify(&key, row_caps, &lookup, finality),
            expected,
            "row {row_caps:?} {lookup:?} finality={}",
            finality.is_some()
        );
    }
    for lookup_kind in [NoLookup, EventuallyConsistent, Authoritative] {
        for dedup in [NoDedup, AtomicByKey] {
            match classify(&key, caps(lookup_kind, dedup), &found, None) {
                Resolution::Recovered(receipt) => {
                    assert_eq!(receipt.outcome, ReceiptOutcome::Accepted);
                    assert_eq!(receipt.operation_id, key.as_str());
                }
                other => panic!("found must recover, got {other:?}"),
            }
        }
    }
    assert_eq!(
        HoldReason::NegativeLookupNotFinal.as_str(),
        "negative_lookup_not_final"
    );
}

// ---------------------------------------------------------------
// Simulated create provider (independent effect counter)
// ---------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fault {
    None,
    /// Accepted, reply lost. Visible to lookup at once only when
    /// lookup is authoritative; otherwise visible after settle.
    LoseReply,
    /// Accepted late, after settle.
    LateAccept,
    /// Never reached the provider.
    DropRequest,
}

struct SimCreateProvider {
    caps: LookupCapabilities,
    created: RefCell<BTreeMap<String, Vec<NativeId>>>,
    visible: RefCell<BTreeSet<String>>,
    lagging: RefCell<BTreeSet<String>>,
    pending: RefCell<BTreeSet<String>>,
    next: Cell<u64>,
}

impl SimCreateProvider {
    fn new(caps: LookupCapabilities) -> Self {
        SimCreateProvider {
            caps,
            created: RefCell::new(BTreeMap::new()),
            visible: RefCell::new(BTreeSet::new()),
            lagging: RefCell::new(BTreeSet::new()),
            pending: RefCell::new(BTreeSet::new()),
            next: Cell::new(1),
        }
    }

    fn make(&self, key: &str) -> Option<NativeId> {
        let mut created = self.created.borrow_mut();
        let items = created.entry(key.to_string()).or_default();
        if self.caps.dedup == DedupKind::AtomicByKey && !items.is_empty() {
            return None;
        }
        let n = self.next.get();
        self.next.set(n + 1);
        let id = NativeId::new(format!("sim-{n}"));
        items.push(id.clone());
        Some(id)
    }

    fn binding(&self, key: &str) -> Option<NativeBinding> {
        self.created
            .borrow()
            .get(key)
            .and_then(|items| items.first().cloned())
            .map(|id| NativeBinding::new(id, Revision::new("sim-r1")))
    }

    fn create(&self, key: &OperationKey, fault: Fault) -> Result<NativeBinding, ()> {
        let k = key.as_str();
        match fault {
            Fault::None => {
                self.make(k);
                self.visible.borrow_mut().insert(k.to_string());
                Ok(self.binding(k).unwrap())
            }
            Fault::LoseReply => {
                self.make(k);
                if self.caps.lookup == LookupKind::Authoritative {
                    self.visible.borrow_mut().insert(k.to_string());
                } else {
                    self.lagging.borrow_mut().insert(k.to_string());
                }
                Err(())
            }
            Fault::LateAccept => {
                self.pending.borrow_mut().insert(k.to_string());
                Err(())
            }
            Fault::DropRequest => Err(()),
        }
    }

    fn lookup(&self, key: &OperationKey) -> LookupResult {
        if self.caps.lookup == LookupKind::None {
            return LookupResult::Unsupported;
        }
        if self.visible.borrow().contains(key.as_str()) {
            LookupResult::Found(self.binding(key.as_str()).unwrap())
        } else {
            LookupResult::NotFound
        }
    }

    /// Finality is offered only while no request for the key can
    /// still be accepted.
    fn finality(&self, key: &OperationKey) -> Option<FinalityProof> {
        if self.pending.borrow().contains(key.as_str()) {
            None
        } else {
            Some(FinalityProof { key: key.clone() })
        }
    }

    fn settle(&self) {
        let pending: Vec<String> = std::mem::take(&mut *self.pending.borrow_mut())
            .into_iter()
            .collect();
        for k in pending {
            self.make(&k);
            self.visible.borrow_mut().insert(k);
        }
        let lagging: Vec<String> = std::mem::take(&mut *self.lagging.borrow_mut())
            .into_iter()
            .collect();
        for k in lagging {
            self.visible.borrow_mut().insert(k);
        }
    }

    fn effects(&self, key: &OperationKey) -> usize {
        self.created
            .borrow()
            .get(key.as_str())
            .map(Vec::len)
            .unwrap_or(0)
    }
}

/// Drive one create through the ledger. Returns the ledger.
fn drive(
    sim: &SimCreateProvider,
    key: &OperationKey,
    faults: &[Fault],
    settle: &[bool],
) -> ReceiptLedger {
    let mut ledger = ReceiptLedger::new();
    let mut attempt = 0;
    for round in 0..settle.len() {
        match ledger.begin(key) {
            BeginDecision::Proceed => {
                let fault = faults.get(attempt).copied().unwrap_or(Fault::None);
                attempt += 1;
                match sim.create(key, fault) {
                    Ok(binding) => ledger.record_accepted(key, Some(binding)).unwrap(),
                    Err(()) => ledger.record_unknown(key).unwrap(),
                }
            }
            BeginDecision::AlreadyEffective(_) => break,
            BeginDecision::MustReconcile => {
                let lookup = sim.lookup(key);
                let finality = sim.finality(key);
                ledger
                    .reconcile(key, sim.caps, &lookup, finality.as_ref())
                    .unwrap();
            }
        }
        if settle[round] {
            sim.settle();
        }
    }
    ledger
}

fn create_key() -> OperationKey {
    OperationKey::for_effect(
        &item(),
        &PlannedEffect::CreateCounterpart { logical_id: item() },
    )
}

/// FI09 / P05: a create whose reply is lost, against a provider
/// with no lookup and no dedup, is held and never resent.
#[test]
fn lost_create_without_lookup_is_held() {
    let key = create_key();
    let sim = SimCreateProvider::new(LookupCapabilities::default());
    assert_eq!(sim.caps.lookup, LookupKind::None);
    assert_eq!(sim.caps.dedup, DedupKind::None);
    let ledger = drive(&sim, &key, &[Fault::LoseReply], &[false; 8]);
    sim.settle();
    assert_eq!(
        sim.effects(&key),
        1,
        "one create landed and none was resent"
    );
    assert_eq!(
        ledger.entry(&key).unwrap().state,
        LedgerState::UnknownOutcome {
            last_hold: Some(HoldReason::NoLookupPrimitive)
        }
    );
    let mut ledger = ledger;
    assert_eq!(ledger.begin(&key), BeginDecision::MustReconcile);
}

/// FI09: late acceptance after a negative, eventually consistent
/// lookup. The negative lookup holds; the later lookup recovers the
/// one effect.
#[test]
fn late_acceptance_after_negative_eventual_lookup_is_held_then_recovered() {
    let key = create_key();
    let sim = SimCreateProvider::new(caps(LookupKind::EventuallyConsistent, DedupKind::None));
    let mut ledger = ReceiptLedger::new();
    assert_eq!(ledger.begin(&key), BeginDecision::Proceed);
    assert!(sim.create(&key, Fault::LateAccept).is_err());
    ledger.record_unknown(&key).unwrap();
    assert_eq!(ledger.begin(&key), BeginDecision::MustReconcile);
    let first = ledger
        .reconcile(
            &key,
            sim.caps,
            &sim.lookup(&key),
            sim.finality(&key).as_ref(),
        )
        .unwrap();
    assert_eq!(first, Resolution::Held(HoldReason::NegativeLookupNotFinal));
    assert_eq!(ledger.begin(&key), BeginDecision::MustReconcile);
    sim.settle();
    let second = ledger
        .reconcile(
            &key,
            sim.caps,
            &sim.lookup(&key),
            sim.finality(&key).as_ref(),
        )
        .unwrap();
    assert!(matches!(second, Resolution::Recovered(_)));
    assert!(matches!(
        ledger.begin(&key),
        BeginDecision::AlreadyEffective(_)
    ));
    assert_eq!(sim.effects(&key), 1);
}

/// A dropped request against an authoritative provider with
/// finality may be retried once, and the retry lands once.
#[test]
fn dropped_create_with_finality_retries_once() {
    let key = create_key();
    let sim = SimCreateProvider::new(caps(LookupKind::Authoritative, DedupKind::None));
    let ledger = drive(&sim, &key, &[Fault::DropRequest, Fault::None], &[false; 6]);
    assert_eq!(sim.effects(&key), 1);
    assert!(matches!(
        ledger.entry(&key).unwrap().state,
        LedgerState::Accepted(Some(_))
    ));
}

fn fault_strategy() -> impl Strategy<Value = Fault> {
    prop_oneof![
        Just(Fault::None),
        Just(Fault::LoseReply),
        Just(Fault::LateAccept),
        Just(Fault::DropRequest),
    ]
}

fn caps_strategy() -> impl Strategy<Value = LookupCapabilities> {
    (
        prop_oneof![
            Just(LookupKind::None),
            Just(LookupKind::EventuallyConsistent),
            Just(LookupKind::Authoritative),
        ],
        prop_oneof![Just(DedupKind::None), Just(DedupKind::AtomicByKey)],
    )
        .prop_map(|(lookup, dedup)| LookupCapabilities { lookup, dedup })
}

proptest! {
    /// P05: the same operation key causes at most one logical
    /// effect, whatever the provider's capabilities and faults; and
    /// whenever the ledger says the operation took effect, exactly
    /// one effect exists.
    #[test]
    fn same_key_has_at_most_one_logical_effect(
        sim_caps in caps_strategy(),
        faults in proptest::collection::vec(fault_strategy(), 1..6),
        settle in proptest::collection::vec(any::<bool>(), 1..12),
    ) {
        let key = create_key();
        let sim = SimCreateProvider::new(sim_caps);
        let ledger = drive(&sim, &key, &faults, &settle);
        sim.settle();
        prop_assert!(sim.effects(&key) <= 1, "duplicate effects: {}", sim.effects(&key));
        match &ledger.entry(&key).unwrap().state {
            LedgerState::Accepted(_) | LedgerState::Verified(_) => {
                prop_assert_eq!(sim.effects(&key), 1);
            }
            LedgerState::RetryAuthorized(basis) => {
                let dedup = sim_caps.dedup == DedupKind::AtomicByKey;
                let finality = sim_caps.lookup == LookupKind::Authoritative;
                prop_assert!(dedup || finality, "retry without a primitive: {basis:?}");
            }
            _ => {}
        }
    }
}
