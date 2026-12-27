//! REC-05b native-safe create/update/retirement effect tests (issue
//! #18365, plan step 8).
//!
//! Oracles, per the plan: the exact original native ID, revision and
//! whole-item projection (URL, autofill and unknown fields included)
//! read straight from the fake's store, plus the fake's ordered
//! per-provider call trace with update/create/forbidden-put counters
//! and the journal's event order. The fake refuses every
//! name-addressed put and has no delete, so a replacement of an
//! existing native ID cannot happen silently. Accepted is not
//! verified; an unrecoverable prior value holds and is never papered
//! over with fabricated history.
//!
//! Red state before this slice: `reconcile::apply` was the inert
//! step-1 placeholder (only an `OWNING_STEP` constant), so the named
//! tests `approved_unpaired_addition_creates_only_new_counterpart`,
//! `native_id_and_autofill_survive_stale_password_update` and
//! `accepted_reply_is_not_readback_verified` could not compile
//! against it. That was the recorded failing state.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use fleet_secrets::SecretValue;
use fleet_secrets::provider::GenericPutPort;
use fleet_secrets::reconcile::apply::{
    Applier, ApplyCall, ApplyConflict, ApplyHold, ApplyOutcome, ApplyState, CreateInput,
    CreateScope, FakeApplyProvider, HistoryProof, ItemProjection, RETIREMENT_FIELD, RetireInput,
    ReviewedAddition, UPDATE_OPERATION, UnverifiedReason, UpdateInput,
};
use fleet_secrets::reconcile::contract::{
    EncryptedArtifactRef, EventKind, EventRecord, FieldValue, GuardLevel, JournalPort, LogicalId,
    MappingVersion, NativeBinding, NativeId, Plan, PlanApproval, PlannedEffect, PolicyVersion,
    PortError, Revision, ScopeEpoch, ScopeId,
};
use fleet_secrets::reconcile::deletion::{DeletionAuthority, Disposition, MissingReason};
use fleet_secrets::reconcile::guards::{
    AcknowledgedRisk, GuardEvidence, LedgerState, LookupCapabilities, LookupKind, OperationKey,
    ReviewReason, WeakerModeApproval,
};
use fleet_secrets::reconcile::history::{
    FakeHistoryReplica, HistoryDate, HistoryMirror, HistoryReason, HistoryRecord, HistoryState,
    PriorValue, ReceiptKey, VerifiedHistory,
};
use fleet_secrets::reconcile::journal::{
    EncryptedJournal, JournalConfig, JournalKey, Keyring, MemFrameStore, OsNonceSource, SecrecyScan,
};

/// A journal fake with fail injection; duplicate event IDs are
/// refused like the real journal does.
#[derive(Default)]
struct VecJournal {
    events: Mutex<Vec<EventRecord>>,
    failing: Mutex<bool>,
}

impl VecJournal {
    fn set_failing(&self, failing: bool) {
        *self.failing.lock().unwrap() = failing;
    }
    fn kinds(&self) -> Vec<EventKind> {
        self.events.lock().unwrap().iter().map(|e| e.kind).collect()
    }
}

impl JournalPort for VecJournal {
    fn append(&self, event: &EventRecord) -> Result<u64, PortError> {
        if *self.failing.lock().unwrap() {
            return Err(PortError("fsync failed".to_string()));
        }
        let mut events = self.events.lock().unwrap();
        if events.iter().any(|e| e.event_id == event.event_id) {
            return Err(PortError("duplicate event id".to_string()));
        }
        events.push(event.clone());
        Ok(events.len() as u64)
    }
    fn prefix_len(&self) -> Result<u64, PortError> {
        Ok(self.events.lock().unwrap().len() as u64)
    }
}

const WRITE_EVENTS: [EventKind; 3] = [
    EventKind::WriteIntent,
    EventKind::WriteAccepted,
    EventKind::ReadbackVerified,
];

fn present(s: &str) -> FieldValue {
    FieldValue::Present(SecretValue::from_resolved(s.to_string()))
}

fn item() -> LogicalId {
    LogicalId::new("item-1")
}

fn authoritative() -> LookupCapabilities {
    LookupCapabilities {
        lookup: LookupKind::Authoritative,
        ..LookupCapabilities::default()
    }
}

fn atomic_evidence() -> Vec<GuardEvidence> {
    vec![GuardEvidence::ProviderPrimitive {
        level: GuardLevel::AtomicPrecondition,
        operation: UPDATE_OPERATION.to_string(),
        evidence_version: 1,
    }]
}

fn make_plan(
    effects: Vec<PlannedEffect>,
    catalog: &[&str],
    history: &[&str],
) -> (Plan, PlanApproval) {
    let plan = Plan::new(
        "plan-1",
        item(),
        effects,
        catalog.iter().map(|s| s.to_string()).collect(),
        history.iter().map(|s| s.to_string()).collect(),
        4,
        10,
        ScopeEpoch(1),
        MappingVersion(1),
        PolicyVersion(1),
    );
    let approval = PlanApproval {
        plan_id: plan.plan_id().to_string(),
        plan_digest: plan.digest(),
        approver: "reviewer-1".to_string(),
    };
    (plan, approval)
}

fn history_record(
    source: &NativeBinding,
    reason: HistoryReason,
    prior: PriorValue,
) -> HistoryRecord {
    HistoryRecord::new(
        item(),
        reason,
        HistoryDate::parse("2026-12-02").unwrap(),
        source.clone(),
        prior,
    )
    .unwrap()
}

fn recoverable() -> PriorValue {
    PriorValue::Recoverable(EncryptedArtifactRef::new("snap-1", "ab".repeat(32)))
}

/// Mirror `record` to op and bws (bws optionally down) and return the
/// verified-history authorization, if step 7 grants one.
fn mirrored(record: &HistoryRecord, required: &[&str], bws_down: bool) -> Option<VerifiedHistory> {
    let journal = VecJournal::default();
    let key = ReceiptKey::new(1, [7u8; 32]);
    let op = FakeHistoryReplica::new("op");
    let bws = FakeHistoryReplica::new("bws");
    bws.set_down(bws_down);
    let mut state = HistoryState::new();
    let report = HistoryMirror::new(&journal, &key, &OsNonceSource, "run-h")
        .unwrap()
        .with_replica("op", &op, authoritative())
        .unwrap()
        .with_replica("bws", &bws, authoritative())
        .unwrap()
        .mirror(&mut state, record, required)
        .ok()?;
    report.authorization().cloned()
}

/// The target item a password rotation updates.
fn seed_target(target: &FakeApplyProvider) -> ItemProjection {
    target.seed(vec![
        ("password", present("old-secret")),
        ("url", present("https://login.example.invalid")),
        ("autofill", present("on")),
        ("x-unknown-section", present("keep-me")),
    ])
}

fn update_effect(pre: &ItemProjection) -> PlannedEffect {
    PlannedEffect::UpdateNativeField {
        binding: pre.binding.clone(),
        field_id: "password".to_string(),
    }
}

fn update_plan(pre: &ItemProjection) -> (Plan, PlanApproval) {
    make_plan(
        vec![update_effect(pre)],
        &["password", "url", "autofill"],
        &["op", "bws"],
    )
}

fn update_input<'a>(
    plan: &'a Plan,
    approval: &'a PlanApproval,
    pre: &'a ItemProjection,
    evidence: &'a [GuardEvidence],
    weaker: Option<&'a WeakerModeApproval>,
    history: Option<HistoryProof<'a>>,
) -> UpdateInput<'a> {
    UpdateInput {
        plan,
        approval,
        preflight: pre,
        field_id: "password",
        value: present("new-secret"),
        other_peers: Vec::new(),
        evidence,
        weaker,
        history,
        caps: authoritative(),
    }
}

fn expected_after(
    pre: &ItemProjection,
    field: &str,
    value: FieldValue,
) -> BTreeMap<String, FieldValue> {
    let mut fields = pre.fields.clone();
    fields.insert(field.to_string(), value);
    fields
}

// ---------------------------------------------------------------
// Create
// ---------------------------------------------------------------

fn source_item() -> ItemProjection {
    ItemProjection {
        binding: NativeBinding::new(NativeId::new("op-native-9"), Revision::new("rev-3")),
        fields: [
            ("title", present("shared-title")),
            ("password", present("brand-new")),
            ("url", present("https://new.example.invalid")),
            ("x-op-section", present("notes")),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect(),
    }
}

fn reviewed() -> ReviewedAddition {
    ReviewedAddition {
        decision_id: "decision-7".to_string(),
        logical_id: item(),
        destination: "bws".to_string(),
        scope_id: ScopeId::new("scope-a"),
        scope_epoch: ScopeEpoch(1),
    }
}

fn scope() -> CreateScope {
    CreateScope {
        destination: "bws".to_string(),
        scope_id: ScopeId::new("scope-a"),
        scope_epoch: ScopeEpoch(1),
    }
}

fn create_plan() -> (Plan, PlanApproval) {
    make_plan(
        vec![PlannedEffect::CreateCounterpart { logical_id: item() }],
        &["title", "password", "url"],
        &[],
    )
}

#[test]
fn approved_unpaired_addition_creates_only_new_counterpart() {
    let journal = VecJournal::default();
    let target = FakeApplyProvider::new(GuardLevel::Unguarded, authoritative());
    // An unrelated record that happens to share the title.
    let existing = target.seed(vec![
        ("title", present("shared-title")),
        ("password", present("someone-else")),
    ]);
    let source = source_item();
    let (plan, approval) = create_plan();
    let addition = reviewed();
    let input = CreateInput {
        plan: &plan,
        approval: &approval,
        addition: Some(&addition),
        scope: scope(),
        established_target: None,
        source: &source,
        source_refreshed: Revision::new("rev-3"),
    };
    let applier = Applier::new(&journal, "run-1");
    let mut state = ApplyState::new();

    let receipt = match applier.apply_create(&mut state, &target, &input) {
        ApplyOutcome::Verified(r) => r,
        other => panic!("expected verified create, got {other:?}"),
    };
    assert_ne!(receipt.binding.native_id, existing.binding.native_id);
    assert!(receipt.residual_risk.is_none());
    // Full fidelity: the new item holds exactly the source projection.
    assert_eq!(
        target.item(&receipt.binding.native_id).unwrap().fields,
        source.fields
    );
    // The same-title record is untouched: same ID, revision, fields.
    assert_eq!(target.item(&existing.binding.native_id).unwrap(), existing);
    assert_eq!(target.item_count(), 2);
    assert_eq!(target.create_count(), 1);
    assert_eq!(target.update_count(), 0);
    assert_eq!(target.forbidden_count(), 0);
    assert_eq!(journal.kinds(), WRITE_EVENTS.to_vec());
    // The trace is intent-ordered: one create, then the readback.
    let key = OperationKey::for_effect(
        &item(),
        &PlannedEffect::CreateCounterpart { logical_id: item() },
    );
    assert_eq!(
        target.calls(),
        vec![
            ApplyCall::Create {
                operation_key: key.as_str().to_string()
            },
            ApplyCall::Read {
                native_id: receipt.binding.native_id.as_str().to_string()
            },
        ]
    );

    // A replay is idempotent: no second create, no new events.
    let again = applier.apply_create(&mut state, &target, &input);
    assert_eq!(again, ApplyOutcome::Verified(receipt));
    assert_eq!(target.create_count(), 1);
    assert_eq!(journal.kinds().len(), 3);
}

#[test]
fn addition_without_review_or_complete_projection_creates_nothing() {
    let journal = VecJournal::default();
    let target = FakeApplyProvider::new(GuardLevel::Unguarded, authoritative());
    let source = source_item();
    let (plan, approval) = create_plan();
    let applier = Applier::new(&journal, "run-1");
    let mut state = ApplyState::new();
    let good = reviewed();
    let other_epoch = ReviewedAddition {
        scope_epoch: ScopeEpoch(2),
        ..reviewed()
    };
    let bound = NativeBinding::new(NativeId::new("bws-1"), Revision::new("r1"));

    let run = |addition: Option<&ReviewedAddition>,
               established: Option<&NativeBinding>,
               plan: &Plan,
               approval: &PlanApproval,
               refreshed: &str,
               state: &mut ApplyState| {
        applier.apply_create(
            state,
            &target,
            &CreateInput {
                plan,
                approval,
                addition,
                scope: scope(),
                established_target: established,
                source: &source,
                source_refreshed: Revision::new(refreshed),
            },
        )
    };

    assert_eq!(
        run(None, None, &plan, &approval, "rev-3", &mut state),
        ApplyOutcome::Held(ApplyHold::AdditionNotReviewed)
    );
    assert_eq!(
        run(
            Some(&other_epoch),
            None,
            &plan,
            &approval,
            "rev-3",
            &mut state
        ),
        ApplyOutcome::Held(ApplyHold::AdditionNotReviewed)
    );
    assert_eq!(
        run(
            Some(&good),
            Some(&bound),
            &plan,
            &approval,
            "rev-3",
            &mut state
        ),
        ApplyOutcome::Conflict(ApplyConflict::TargetAlreadyBound(bound.clone()))
    );
    let drifted = PlanApproval {
        plan_digest: "0".repeat(64),
        ..approval.clone()
    };
    assert_eq!(
        run(Some(&good), None, &plan, &drifted, "rev-3", &mut state),
        ApplyOutcome::Held(ApplyHold::ApprovalDrift)
    );
    let (wide, wide_ok) = make_plan(
        vec![PlannedEffect::CreateCounterpart { logical_id: item() }],
        &["title", "password", "url", "totp"],
        &[],
    );
    assert_eq!(
        run(Some(&good), None, &wide, &wide_ok, "rev-3", &mut state),
        ApplyOutcome::Held(ApplyHold::IncompleteProjection)
    );
    assert!(matches!(
        run(Some(&good), None, &plan, &approval, "rev-4", &mut state),
        ApplyOutcome::Conflict(ApplyConflict::Revision { .. })
    ));
    assert_eq!(target.create_count(), 0);
    assert_eq!(target.item_count(), 0);
    assert!(journal.kinds().is_empty());
}

#[test]
fn lost_create_reply_is_recovered_by_lookup_not_duplicated() {
    let source = source_item();
    let (plan, approval) = create_plan();
    let addition = reviewed();
    let input = CreateInput {
        plan: &plan,
        approval: &approval,
        addition: Some(&addition),
        scope: scope(),
        established_target: None,
        source: &source,
        source_refreshed: Revision::new("rev-3"),
    };

    // With an authoritative lookup the lost reply is recovered.
    let journal = VecJournal::default();
    let target = FakeApplyProvider::new(GuardLevel::Unguarded, authoritative());
    target.lose_next_create_reply();
    let mut state = ApplyState::new();
    let outcome = Applier::new(&journal, "run-1").apply_create(&mut state, &target, &input);
    assert!(matches!(outcome, ApplyOutcome::Verified(_)), "{outcome:?}");
    assert_eq!(target.create_count(), 1);
    assert_eq!(target.item_count(), 1);

    // With no lookup primitive it holds, and stays held without a
    // second create on the next call.
    let journal = VecJournal::default();
    let blind = FakeApplyProvider::new(GuardLevel::Unguarded, LookupCapabilities::default());
    blind.lose_next_create_reply();
    let mut state = ApplyState::new();
    let applier = Applier::new(&journal, "run-1");
    for _ in 0..2 {
        assert!(matches!(
            applier.apply_create(&mut state, &blind, &input),
            ApplyOutcome::Held(ApplyHold::Unknown(_))
        ));
    }
    assert_eq!(blind.create_count(), 1);
    assert!(!journal.kinds().contains(&EventKind::ReadbackVerified));
}

// ---------------------------------------------------------------
// Update
// ---------------------------------------------------------------

#[test]
fn native_id_and_autofill_survive_stale_password_update() {
    let journal = VecJournal::default();
    let target = FakeApplyProvider::new(GuardLevel::AtomicPrecondition, authoritative());
    let pre = seed_target(&target);
    let record = history_record(
        &pre.binding,
        HistoryReason::RetiredSuperseded,
        recoverable(),
    );
    let verified = mirrored(&record, &["op", "bws"], false).unwrap();
    let (plan, approval) = update_plan(&pre);
    let evidence = atomic_evidence();
    let proof = HistoryProof {
        record: &record,
        verified: &verified,
    };
    let applier = Applier::new(&journal, "run-1");
    let mut state = ApplyState::new();

    let outcome = applier.apply_update(
        &mut state,
        &target,
        update_input(&plan, &approval, &pre, &evidence, None, Some(proof)),
    );
    let receipt = match outcome {
        ApplyOutcome::Verified(r) => r,
        other => panic!("expected verified update, got {other:?}"),
    };
    // Exact original native ID, a new revision, every other field
    // (URL, autofill, unknown section) unchanged.
    assert_eq!(receipt.binding.native_id, pre.binding.native_id);
    assert_ne!(receipt.binding.revision, pre.binding.revision);
    let stored = target.item(&pre.binding.native_id).unwrap();
    assert_eq!(stored.binding, receipt.binding);
    assert_eq!(
        stored.fields,
        expected_after(&pre, "password", present("new-secret"))
    );
    assert!(receipt.residual_risk.is_none());
    assert_eq!(target.update_count(), 1);
    assert_eq!(target.create_count(), 0);
    assert_eq!(target.forbidden_count(), 0);
    assert_eq!(target.item_count(), 1);
    assert_eq!(journal.kinds(), WRITE_EVENTS.to_vec());

    // Stale preflight: an external edit lands after the plan was
    // made. The update conflicts and the edit survives.
    let journal = VecJournal::default();
    let target = FakeApplyProvider::new(GuardLevel::AtomicPrecondition, authoritative());
    let pre = seed_target(&target);
    let record = history_record(
        &pre.binding,
        HistoryReason::RetiredSuperseded,
        recoverable(),
    );
    let verified = mirrored(&record, &["op", "bws"], false).unwrap();
    let (plan, approval) = update_plan(&pre);
    target.external_edit(&pre.binding.native_id, "autofill", present("off"));
    let mut state = ApplyState::new();
    let outcome = Applier::new(&journal, "run-1").apply_update(
        &mut state,
        &target,
        update_input(
            &plan,
            &approval,
            &pre,
            &evidence,
            None,
            Some(HistoryProof {
                record: &record,
                verified: &verified,
            }),
        ),
    );
    assert!(
        matches!(
            outcome,
            ApplyOutcome::Conflict(ApplyConflict::Revision { .. })
        ),
        "{outcome:?}"
    );
    assert_eq!(target.update_count(), 0);
    let stored = target.item(&pre.binding.native_id).unwrap();
    assert_eq!(stored.fields.get("autofill"), Some(&present("off")));
    assert_eq!(stored.fields.get("password"), Some(&present("old-secret")));
    assert!(journal.kinds().is_empty());
}

#[test]
fn accepted_reply_is_not_readback_verified() {
    let journal = VecJournal::default();
    let target = FakeApplyProvider::new(GuardLevel::AtomicPrecondition, authoritative());
    let pre = seed_target(&target);
    let record = history_record(
        &pre.binding,
        HistoryReason::RetiredSuperseded,
        recoverable(),
    );
    let verified = mirrored(&record, &["op", "bws"], false).unwrap();
    let (plan, approval) = update_plan(&pre);
    let evidence = atomic_evidence();
    let proof = HistoryProof {
        record: &record,
        verified: &verified,
    };
    let applier = Applier::new(&journal, "run-1");
    let mut state = ApplyState::new();
    let key = OperationKey::for_effect(&item(), &update_effect(&pre));

    // The provider accepts, then the readback is denied.
    target.deny_reads_after_next_update();
    let outcome = applier.apply_update(
        &mut state,
        &target,
        update_input(&plan, &approval, &pre, &evidence, None, Some(proof)),
    );
    match &outcome {
        ApplyOutcome::AcceptedUnverified {
            binding: Some(b),
            reason: UnverifiedReason::ReadbackUnavailable,
            ..
        } => assert_eq!(b.native_id, pre.binding.native_id),
        other => panic!("expected accepted-unverified, got {other:?}"),
    }
    assert!(matches!(
        state.ledger.entry(&key).unwrap().state,
        LedgerState::Accepted(_)
    ));
    assert_eq!(
        journal.kinds(),
        vec![EventKind::WriteIntent, EventKind::WriteAccepted]
    );

    // Once the item can be read, the same call verifies it without a
    // second write.
    target.set_deny_reads(false);
    let outcome = applier.apply_update(
        &mut state,
        &target,
        update_input(&plan, &approval, &pre, &evidence, None, Some(proof)),
    );
    assert!(matches!(outcome, ApplyOutcome::Verified(_)), "{outcome:?}");
    assert_eq!(target.update_count(), 1);
    assert_eq!(journal.kinds(), WRITE_EVENTS.to_vec());

    // A provider that rewrites the native envelope (drops autofill)
    // is accepted but contradicts the projection: never verified.
    let journal = VecJournal::default();
    let target = FakeApplyProvider::new(GuardLevel::AtomicPrecondition, authoritative());
    let pre = seed_target(&target);
    let record = history_record(
        &pre.binding,
        HistoryReason::RetiredSuperseded,
        recoverable(),
    );
    let verified = mirrored(&record, &["op", "bws"], false).unwrap();
    let (plan, approval) = update_plan(&pre);
    target.rewrite_envelope_on_update("autofill");
    let mut state = ApplyState::new();
    let outcome = Applier::new(&journal, "run-1").apply_update(
        &mut state,
        &target,
        update_input(
            &plan,
            &approval,
            &pre,
            &evidence,
            None,
            Some(HistoryProof {
                record: &record,
                verified: &verified,
            }),
        ),
    );
    assert!(
        matches!(
            outcome,
            ApplyOutcome::AcceptedUnverified {
                reason: UnverifiedReason::ReadbackMismatch,
                ..
            }
        ),
        "{outcome:?}"
    );
    assert!(!journal.kinds().contains(&EventKind::ReadbackVerified));
}

#[test]
fn unguarded_sensitive_update_refuses_and_weaker_mode_is_risk_labeled() {
    // Default: an unguarded port refuses a protected write before
    // any call, and a Fleet lease never upgrades the guard.
    let journal = VecJournal::default();
    let target = FakeApplyProvider::new(GuardLevel::Unguarded, authoritative());
    let pre = seed_target(&target);
    let record = history_record(
        &pre.binding,
        HistoryReason::RetiredSuperseded,
        recoverable(),
    );
    let verified = mirrored(&record, &["op", "bws"], false).unwrap();
    let (plan, approval) = update_plan(&pre);
    let proof = HistoryProof {
        record: &record,
        verified: &verified,
    };
    let lease = vec![GuardEvidence::FleetLease {
        holder: "fleet".to_string(),
    }];
    let applier = Applier::new(&journal, "run-1");
    let mut state = ApplyState::new();
    let outcome = applier.apply_update(
        &mut state,
        &target,
        update_input(&plan, &approval, &pre, &lease, None, Some(proof)),
    );
    assert_eq!(
        outcome,
        ApplyOutcome::Held(ApplyHold::NeedsReview(
            ReviewReason::UnguardedWithoutWeakerApproval
        ))
    );
    assert_eq!(target.update_count(), 0);
    assert!(journal.kinds().is_empty());

    // A separate named weaker-mode approval for this exact plan gets
    // past review, but a protected value still cannot ride an
    // unguarded write: the port refuses before any effect.
    let weaker_for = |plan: &Plan| WeakerModeApproval {
        plan_id: plan.plan_id().to_string(),
        plan_digest: plan.digest(),
        policy_name: "weaker-unguarded-metadata".to_string(),
        approver: "reviewer-2".to_string(),
        risk: AcknowledgedRisk::PossibleLostUpdate,
    };
    let weaker = weaker_for(&plan);
    let outcome = applier.apply_update(
        &mut state,
        &target,
        update_input(&plan, &approval, &pre, &lease, Some(&weaker), Some(proof)),
    );
    assert!(
        matches!(outcome, ApplyOutcome::Refused { .. }),
        "{outcome:?}"
    );
    assert_eq!(target.update_count(), 0);
    assert_eq!(target.item(&pre.binding.native_id).unwrap(), pre);

    // A non-protected field under its own weaker-mode approval lands,
    // and the receipt carries the residual risk, which never claims
    // an unseen edit is recoverable.
    let url_effect = PlannedEffect::UpdateNativeField {
        binding: pre.binding.clone(),
        field_id: "url".to_string(),
    };
    let (url_plan, url_approval) = make_plan(
        vec![url_effect],
        &["password", "url", "autofill"],
        &["op", "bws"],
    );
    let url_weaker = weaker_for(&url_plan);
    let outcome = applier.apply_update(
        &mut state,
        &target,
        UpdateInput {
            field_id: "url",
            value: FieldValue::Empty,
            ..update_input(
                &url_plan,
                &url_approval,
                &pre,
                &lease,
                Some(&url_weaker),
                Some(proof),
            )
        },
    );
    let receipt = match outcome {
        ApplyOutcome::Verified(r) => r,
        other => panic!("expected verified weaker-mode update, got {other:?}"),
    };
    let risk = receipt.residual_risk.unwrap();
    assert_eq!(risk.policy_name, "weaker-unguarded-metadata");
    assert_eq!(risk.plan_digest, url_plan.digest());
    assert!(!risk.recovers_unseen_edit());
    assert_eq!(target.update_count(), 1);
    assert_eq!(
        target.item(&pre.binding.native_id).unwrap().fields,
        expected_after(&pre, "url", FieldValue::Empty)
    );
}

#[test]
fn update_without_verified_history_holds() {
    let journal = VecJournal::default();
    let target = FakeApplyProvider::new(GuardLevel::AtomicPrecondition, authoritative());
    let pre = seed_target(&target);
    let (plan, approval) = update_plan(&pre);
    let evidence = atomic_evidence();
    let applier = Applier::new(&journal, "run-1");
    let mut state = ApplyState::new();
    let run = |history: Option<HistoryProof<'_>>, state: &mut ApplyState| {
        applier.apply_update(
            state,
            &target,
            update_input(&plan, &approval, &pre, &evidence, None, history),
        )
    };

    // No history at all.
    assert_eq!(
        run(None, &mut state),
        ApplyOutcome::Held(ApplyHold::NoVerifiedHistory)
    );

    // Unrecoverable prior value: step 7 grants no authorization, so
    // there is no history to fabricate from.
    let unrecoverable = history_record(
        &pre.binding,
        HistoryReason::RetiredSuperseded,
        PriorValue::Unrecoverable,
    );
    assert!(mirrored(&unrecoverable, &["op", "bws"], false).is_none());

    // Second replica down: no authorization either.
    let record = history_record(
        &pre.binding,
        HistoryReason::RetiredSuperseded,
        recoverable(),
    );
    assert!(mirrored(&record, &["op", "bws"], true).is_none());

    // History that covers only one of the plan's destinations.
    let only_op = mirrored(&record, &["op"], false).unwrap();
    assert_eq!(
        run(
            Some(HistoryProof {
                record: &record,
                verified: &only_op
            }),
            &mut state
        ),
        ApplyOutcome::Held(ApplyHold::HistoryMismatch)
    );

    // A deletion history does not authorize a rotation.
    let deletion = history_record(&pre.binding, HistoryReason::DeletedOnSource, recoverable());
    let deletion_ok = mirrored(&deletion, &["op", "bws"], false).unwrap();
    assert_eq!(
        run(
            Some(HistoryProof {
                record: &deletion,
                verified: &deletion_ok
            }),
            &mut state
        ),
        ApplyOutcome::Held(ApplyHold::HistoryMismatch)
    );

    // History for another binding of the item does not count.
    let other = history_record(
        &NativeBinding::new(NativeId::new("other-native"), Revision::new("r9")),
        HistoryReason::RetiredSuperseded,
        recoverable(),
    );
    let other_ok = mirrored(&other, &["op", "bws"], false).unwrap();
    assert_eq!(
        run(
            Some(HistoryProof {
                record: &other,
                verified: &other_ok
            }),
            &mut state
        ),
        ApplyOutcome::Held(ApplyHold::HistoryMismatch)
    );

    assert_eq!(target.update_count(), 0);
    assert!(journal.kinds().is_empty());
}

#[test]
fn lost_update_reply_is_reconciled_by_readback_not_retried() {
    let journal = VecJournal::default();
    let target = FakeApplyProvider::new(GuardLevel::AtomicPrecondition, authoritative());
    let pre = seed_target(&target);
    let record = history_record(
        &pre.binding,
        HistoryReason::RetiredSuperseded,
        recoverable(),
    );
    let verified = mirrored(&record, &["op", "bws"], false).unwrap();
    let (plan, approval) = update_plan(&pre);
    let evidence = atomic_evidence();
    let proof = HistoryProof {
        record: &record,
        verified: &verified,
    };
    target.lose_next_update_reply();
    let mut state = ApplyState::new();
    let outcome = Applier::new(&journal, "run-1").apply_update(
        &mut state,
        &target,
        update_input(&plan, &approval, &pre, &evidence, None, Some(proof)),
    );
    assert!(matches!(outcome, ApplyOutcome::Verified(_)), "{outcome:?}");
    assert_eq!(target.update_count(), 1);
    assert_eq!(
        target.item(&pre.binding.native_id).unwrap().fields,
        expected_after(&pre, "password", present("new-secret"))
    );
}

#[test]
fn journal_failure_blocks_write() {
    let journal = VecJournal::default();
    let target = FakeApplyProvider::new(GuardLevel::AtomicPrecondition, authoritative());
    let pre = seed_target(&target);
    let record = history_record(
        &pre.binding,
        HistoryReason::RetiredSuperseded,
        recoverable(),
    );
    let verified = mirrored(&record, &["op", "bws"], false).unwrap();
    let (plan, approval) = update_plan(&pre);
    let evidence = atomic_evidence();
    let proof = HistoryProof {
        record: &record,
        verified: &verified,
    };
    let applier = Applier::new(&journal, "run-1");
    let mut state = ApplyState::new();
    let key = OperationKey::for_effect(&item(), &update_effect(&pre));

    journal.set_failing(true);
    assert_eq!(
        applier.apply_update(
            &mut state,
            &target,
            update_input(&plan, &approval, &pre, &evidence, None, Some(proof)),
        ),
        ApplyOutcome::Held(ApplyHold::JournalFailed)
    );
    assert_eq!(target.update_count(), 0);
    assert_eq!(
        state.ledger.entry(&key).unwrap().state,
        LedgerState::Refused
    );

    journal.set_failing(false);
    let outcome = applier.apply_update(
        &mut state,
        &target,
        update_input(&plan, &approval, &pre, &evidence, None, Some(proof)),
    );
    assert!(matches!(outcome, ApplyOutcome::Verified(_)), "{outcome:?}");
    assert_eq!(target.update_count(), 1);
}

// ---------------------------------------------------------------
// Retirement
// ---------------------------------------------------------------

#[test]
fn retirement_needs_confirmed_deletion_and_deletion_history() {
    let journal = VecJournal::default();
    let target = FakeApplyProvider::new(GuardLevel::AtomicPrecondition, authoritative());
    let pre = seed_target(&target);
    let effect = PlannedEffect::RetireInPlace {
        binding: pre.binding.clone(),
    };
    let (plan, approval) = make_plan(vec![effect], &["password"], &["op", "bws"]);
    let evidence = atomic_evidence();
    let deletion = history_record(&pre.binding, HistoryReason::DeletedOnSource, recoverable());
    let deletion_ok = mirrored(&deletion, &["op", "bws"], false).unwrap();
    let rotation = history_record(
        &pre.binding,
        HistoryReason::RetiredSuperseded,
        recoverable(),
    );
    let rotation_ok = mirrored(&rotation, &["op", "bws"], false).unwrap();
    let applier = Applier::new(&journal, "run-1");
    let mut state = ApplyState::new();
    let run = |disposition: &Disposition, history: HistoryProof<'_>, state: &mut ApplyState| {
        applier.apply_retirement(
            state,
            &target,
            RetireInput {
                plan: &plan,
                approval: &approval,
                preflight: &pre,
                disposition,
                other_peers: Vec::new(),
                evidence: &evidence,
                weaker: None,
                history: Some(history),
                caps: authoritative(),
            },
        )
    };
    let deletion_proof = HistoryProof {
        record: &deletion,
        verified: &deletion_ok,
    };

    // Omission is not authority.
    assert_eq!(
        run(
            &Disposition::MissingUnverifiable(MissingReason::NoAuthority),
            deletion_proof,
            &mut state
        ),
        ApplyOutcome::Held(ApplyHold::NotRetirable)
    );
    let confirmed = Disposition::ConfirmedDeleted(DeletionAuthority::Reviewed {
        decision_id: "decision-del-1".to_string(),
    });
    // A rotation history is not deletion history.
    assert_eq!(
        run(
            &confirmed,
            HistoryProof {
                record: &rotation,
                verified: &rotation_ok
            },
            &mut state
        ),
        ApplyOutcome::Held(ApplyHold::HistoryMismatch)
    );
    assert_eq!(target.update_count(), 0);

    let receipt = match run(&confirmed, deletion_proof, &mut state) {
        ApplyOutcome::Verified(r) => r,
        other => panic!("expected verified retirement, got {other:?}"),
    };
    // Retired in place: same native ID, every field kept, the
    // lifecycle marker added. Nothing deleted or recreated.
    assert_eq!(receipt.binding.native_id, pre.binding.native_id);
    let stored = target.item(&pre.binding.native_id).unwrap();
    assert_eq!(stored.fields.len(), pre.fields.len() + 1);
    for (k, v) in &pre.fields {
        assert_eq!(stored.fields.get(k), Some(v));
    }
    let marker = present(&format!("retired:{}", deletion.history_id().as_str()));
    assert_eq!(stored.fields.get(RETIREMENT_FIELD), Some(&marker));
    assert_eq!(target.item_count(), 1);
    assert_eq!(target.update_count(), 1);
    assert_eq!(target.create_count(), 0);
    assert_eq!(target.forbidden_count(), 0);
    assert_eq!(journal.kinds(), WRITE_EVENTS.to_vec());
}

#[test]
fn name_addressed_put_is_refused_and_never_used() {
    let target = FakeApplyProvider::new(GuardLevel::AtomicPrecondition, authoritative());
    let pre = seed_target(&target);
    assert!(
        target
            .put_by_name("item-1", &SecretValue::from_resolved("x".to_string()))
            .is_err()
    );
    assert_eq!(target.forbidden_count(), 1);
    // The existing item survives under its original native ID.
    assert_eq!(target.item(&pre.binding.native_id).unwrap(), pre);
    assert_eq!(target.item_count(), 1);
}

#[test]
fn apply_events_journal_through_encrypted_journal() {
    let store = Arc::new(MemFrameStore::new());
    let journal = EncryptedJournal::open(JournalConfig {
        journal_id: "journal-apply".to_string(),
        store: Box::new(Arc::clone(&store)),
        keyring: Keyring::new(JournalKey::new(1, [3u8; 32])),
        nonces: Box::new(OsNonceSource),
        anchor: None,
        secrecy: SecrecyScan::none(),
    })
    .unwrap();
    let target = FakeApplyProvider::new(GuardLevel::Unguarded, authoritative());
    let source = source_item();
    let (plan, approval) = create_plan();
    let addition = reviewed();
    let input = CreateInput {
        plan: &plan,
        approval: &approval,
        addition: Some(&addition),
        scope: scope(),
        established_target: None,
        source: &source,
        source_refreshed: Revision::new("rev-3"),
    };
    let applier = Applier::new(&journal, "run-1");
    let mut state = ApplyState::new();
    assert!(matches!(
        applier.apply_create(&mut state, &target, &input),
        ApplyOutcome::Verified(_)
    ));
    let events = journal.events().unwrap();
    let kinds: Vec<EventKind> = events.iter().map(|e| e.record.kind).collect();
    assert_eq!(kinds, WRITE_EVENTS.to_vec());
    assert!(
        events
            .iter()
            .all(|e| e.record.item.as_ref() == Some(&item()))
    );
    // A replay journals nothing new.
    applier.apply_create(&mut state, &target, &input);
    assert_eq!(journal.events().unwrap().len(), 3);
}
