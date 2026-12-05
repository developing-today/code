//! REC-01a contract tests (issue #18363, plan step 1).
//!
//! Oracles, per the plan: explicit contract type/enum goldens, the
//! forbidden delete/create call trace, and separate item/scope
//! identity invariants. Everything runs against the in-memory fake
//! port with synthetic values only.
//!
//! Red state before this slice: the `reconcile` module, `model`,
//! and `provider` modules did not exist, so this file could not
//! compile — that was the recorded failing state; these tests are
//! the green contract the implementation is written against.

use fleet_secrets::SecretValue;
use fleet_secrets::model::{
    FieldValue, GuardLevel, LogicalId, MappingVersion, NativeBinding, NativeId, Observation,
    PolicyVersion, Revision, ScopeEpoch, ScopeId,
};
use fleet_secrets::provider::{
    FakeCall, FakeProvider, FaultHook, GenericPutPort, NativeUpdatePort, NativeUpdateRequest,
    ProviderError,
};
use fleet_secrets::reconcile::contract::{
    ARTIFACT_CIPHER_NAME, EVENT_SCHEMA_VERSION, EncryptedArtifactRef, EventKind, Plan,
    PlanApproval, PlannedEffect, ReadbackProof, ReceiptOutcome, ScopeWatermark, VerifiedItemBase,
};

fn present(value: &str) -> FieldValue {
    FieldValue::Present(SecretValue::from_resolved(value.to_string()))
}

fn seeded_provider() -> (FakeProvider, NativeBinding) {
    let provider = FakeProvider::new(GuardLevel::AtomicPrecondition);
    let binding = provider.seed(
        LogicalId::new("item.alpha"),
        vec![
            ("username".to_string(), present("fixture-user")),
            ("password".to_string(), present("fixture-old-value")),
            ("notes".to_string(), FieldValue::Empty),
        ],
    );
    (provider, binding)
}

/// The headline contract: a native update happens in place against
/// the exact native ID, and the forbidden-call trace proves no
/// delete, create, or generic put ran underneath it.
#[test]
fn native_update_port_cannot_fall_back_to_delete_create() {
    let (provider, binding) = seeded_provider();
    let native_id = binding.native_id.clone();

    let new_revision = provider
        .update_native(&NativeUpdateRequest {
            binding: binding.clone(),
            field_id: "password".to_string(),
            value: present("fixture-new-value"),
            guard: GuardLevel::AtomicPrecondition,
        })
        .expect("guarded native update succeeds");

    // In place: same native ID, new revision, logical binding kept.
    assert_ne!(new_revision, binding.revision);
    assert_eq!(provider.current_revision(&native_id), Some(new_revision));
    assert_eq!(
        provider.logical_of(&native_id),
        Some(LogicalId::new("item.alpha"))
    );

    // The updated field reads back on the same native ID, and an
    // unrelated field survived the update untouched.
    assert_eq!(
        provider
            .read_native_field(&native_id, "password")
            .expect("readback"),
        Observation::Known(present("fixture-new-value"))
    );
    assert_eq!(
        provider
            .read_native_field(&native_id, "username")
            .expect("readback"),
        Observation::Known(present("fixture-user"))
    );

    // Forbidden-call trace: exactly one update; no delete, no
    // create, no generic put anywhere in the trace.
    let trace = provider.trace();
    let updates: Vec<&FakeCall> = trace
        .iter()
        .filter(|c| matches!(c, FakeCall::UpdateNative { .. }))
        .collect();
    assert_eq!(updates.len(), 1, "trace: {trace:?}");
    for call in &trace {
        assert!(
            !matches!(
                call,
                FakeCall::DeleteByName { .. }
                    | FakeCall::CreateByName { .. }
                    | FakeCall::GenericPut { .. }
            ),
            "forbidden fallback call in trace: {call:?}"
        );
    }
}

/// The hostile-fake direction: a generic put by name behaves the
/// legacy way (delete + recreate, new native ID, other fields
/// lost), and therefore cannot satisfy a native update — after a
/// put, the original binding is *gone*, not updated.
#[test]
fn generic_put_cannot_masquerade_as_native_update() {
    let (provider, binding) = seeded_provider();
    let native_id = binding.native_id.clone();

    provider
        .put_by_name(
            "item.alpha",
            &SecretValue::from_resolved("fixture-new-value".to_string()),
        )
        .expect("generic put lands in its own terms");

    // The original native item was not updated: it no longer
    // exists. Whatever the put created has a different native ID.
    assert_eq!(provider.current_revision(&native_id), None);
    assert_eq!(
        provider
            .read_native_field(&native_id, "password")
            .expect("read of the old binding"),
        Observation::Absent
    );
    let trace = provider.trace();
    assert!(
        trace
            .iter()
            .any(|c| matches!(c, FakeCall::DeleteByName { .. })),
        "the put's delete is visible in the trace: {trace:?}"
    );
    assert!(
        trace
            .iter()
            .any(|c| matches!(c, FakeCall::CreateByName { .. })),
        "the put's recreate is visible in the trace: {trace:?}"
    );
    assert!(
        !trace
            .iter()
            .any(|c| matches!(c, FakeCall::UpdateNative { .. })),
        "no native update happened: {trace:?}"
    );
}

/// Typed-state goldens: the five observation states and the three
/// field states are distinct, and known null/empty are not absent.
#[test]
fn typed_state_goldens_distinguish_null_empty_and_absent() {
    assert_eq!(FieldValue::Null.tag(), "null");
    assert_eq!(FieldValue::Empty.tag(), "empty");
    assert_eq!(present("x").tag(), "present");
    assert_ne!(FieldValue::Null, FieldValue::Empty);
    assert_ne!(FieldValue::Null, present(""));
    assert_ne!(FieldValue::Empty, present(""));

    let known_null: Observation<FieldValue> = Observation::Known(FieldValue::Null);
    let known_empty: Observation<FieldValue> = Observation::Known(FieldValue::Empty);
    assert_eq!(known_null.tag(), "known");
    assert_eq!(known_empty.tag(), "known");
    assert_ne!(known_null, Observation::Absent);
    assert_ne!(known_empty, Observation::Absent);
    assert_eq!(Observation::<FieldValue>::Absent.tag(), "absent");
    assert_eq!(
        Observation::<FieldValue>::Inaccessible.tag(),
        "inaccessible"
    );
    assert_eq!(Observation::<FieldValue>::Unknown.tag(), "unknown");
    assert_eq!(Observation::<FieldValue>::Unsupported.tag(), "unsupported");

    // Guard-level goldens are exactly the acceptance contract's
    // three strings.
    assert_eq!(
        GuardLevel::AtomicPrecondition.as_str(),
        "atomic-precondition"
    );
    assert_eq!(
        GuardLevel::SerializedByContract.as_str(),
        "serialized-by-contract"
    );
    assert_eq!(GuardLevel::Unguarded.as_str(), "unguarded");

    // Event/receipt schema goldens.
    assert_eq!(EVENT_SCHEMA_VERSION, 1);
    assert_eq!(EventKind::WriteIntent.as_str(), "write_intent");
    assert_eq!(ReceiptOutcome::UnknownOutcome.as_str(), "unknown_outcome");
    assert_eq!(ARTIFACT_CIPHER_NAME, "AES-256-GCM");
}

/// An unguarded protected write refuses before any effect; an
/// unguarded non-protected write is the port's own business and is
/// not refused by the guard rule.
#[test]
fn unguarded_protected_update_refuses_before_any_effect() {
    let provider = FakeProvider::new(GuardLevel::Unguarded);
    let binding = provider.seed(
        LogicalId::new("item.beta"),
        vec![("password".to_string(), present("fixture-old"))],
    );
    let err = provider
        .update_native(&NativeUpdateRequest {
            binding: binding.clone(),
            field_id: "password".to_string(),
            value: present("fixture-new"),
            guard: GuardLevel::Unguarded,
        })
        .expect_err("unguarded protected write must refuse");
    assert!(matches!(err, ProviderError::GuardRefused { .. }), "{err}");
    // No effect: revision and value are exactly as seeded, and no
    // update reached the trace.
    assert_eq!(
        provider.current_revision(&binding.native_id),
        Some(binding.revision.clone())
    );
    assert!(
        !provider
            .trace()
            .iter()
            .any(|c| matches!(c, FakeCall::UpdateNative { .. })),
        "a refused write must not be traced as an update"
    );
}

/// A stale expected revision refuses with a mismatch and writes
/// nothing (the external-edit-after-preflight case, at contract
/// level).
#[test]
fn stale_revision_refuses_without_writing() {
    let (provider, binding) = seeded_provider();
    let stale = NativeBinding::new(binding.native_id.clone(), Revision::new("fake-rev-999"));
    let err = provider
        .update_native(&NativeUpdateRequest {
            binding: stale,
            field_id: "password".to_string(),
            value: present("fixture-new-value"),
            guard: GuardLevel::AtomicPrecondition,
        })
        .expect_err("stale revision must refuse");
    match err {
        ProviderError::RevisionMismatch {
            expected, actual, ..
        } => {
            assert_eq!(expected, Revision::new("fake-rev-999"));
            assert_eq!(actual, binding.revision);
        }
        other => panic!("expected RevisionMismatch, got {other}"),
    }
    assert_eq!(
        provider.current_revision(&binding.native_id),
        Some(binding.revision.clone())
    );
}

/// The unknown-outcome hook: the effect applies but the caller is
/// told the outcome is unknown — the state step 4 reconciles by
/// lookup instead of blind retry.
#[test]
fn unknown_outcome_hook_reports_unknown_after_apply() {
    let (provider, binding) = seeded_provider();
    provider.arm_fault(FaultHook::UnknownOutcomeNextUpdate);
    let err = provider
        .update_native(&NativeUpdateRequest {
            binding: binding.clone(),
            field_id: "notes".to_string(),
            value: FieldValue::Null,
            guard: GuardLevel::AtomicPrecondition,
        })
        .expect_err("the reply is lost");
    assert!(matches!(err, ProviderError::UnknownOutcome { .. }), "{err}");
    // Lookup reconciles it: the revision moved exactly once.
    let after = provider
        .current_revision(&binding.native_id)
        .expect("item still exists");
    assert_ne!(after, binding.revision);
}

fn sample_base(event_prefix_len: u64) -> VerifiedItemBase {
    let source = NativeBinding::new(NativeId::new("fake-native-1"), Revision::new("fake-rev-1"));
    let target = NativeBinding::new(NativeId::new("fake-native-2"), Revision::new("fake-rev-2"));
    VerifiedItemBase {
        logical_id: LogicalId::new("item.alpha"),
        source: source.clone(),
        target: target.clone(),
        scope_epoch: ScopeEpoch(3),
        mapping_version: MappingVersion(1),
        policy_version: PolicyVersion(1),
        payload_ref: EncryptedArtifactRef::new("artifact-1", "ab".repeat(32)),
        event_prefix_len,
        source_readback: ReadbackProof {
            binding: source,
            field_catalog_digest: "cd".repeat(32),
        },
        target_readback: ReadbackProof {
            binding: target,
            field_catalog_digest: "cd".repeat(32),
        },
    }
}

/// Separate identity invariants: the item base and the scope
/// watermark are different objects with different identities, and
/// moving one never moves the other.
#[test]
fn item_base_and_scope_watermark_are_separate_identities() {
    let base = sample_base(7);
    let watermark = ScopeWatermark {
        scope_id: ScopeId::new("scope.alpha"),
        scope_epoch: ScopeEpoch(3),
        complete_event_prefix_len: 42,
    };
    assert_eq!(base.logical_id.as_str(), "item.alpha");
    assert_eq!(watermark.scope_id.as_str(), "scope.alpha");
    // Advancing the watermark (scope completeness) leaves every
    // item base field untouched.
    let watermark2 = ScopeWatermark {
        complete_event_prefix_len: 99,
        ..watermark.clone()
    };
    assert_eq!(watermark2.complete_event_prefix_len, 99);
    assert_eq!(base.event_prefix_len, 7);
    assert_eq!(base, sample_base(7));
}

proptest::proptest! {
    /// For any event prefixes, a base built at prefix `p` keeps
    /// prefix `p` regardless of the watermark's prefix — the two
    /// counters are independent by construction.
    #[test]
    fn base_prefix_never_follows_watermark(base_prefix in 0u64..10_000, watermark_prefix in 0u64..10_000) {
        let base = sample_base(base_prefix);
        let watermark = ScopeWatermark {
            scope_id: ScopeId::new("scope.alpha"),
            scope_epoch: ScopeEpoch(3),
            complete_event_prefix_len: watermark_prefix,
        };
        proptest::prop_assert_eq!(base.event_prefix_len, base_prefix);
        proptest::prop_assert_eq!(watermark.complete_event_prefix_len, watermark_prefix);
    }
}

fn sample_plan() -> Plan {
    Plan::new(
        "plan-1",
        LogicalId::new("item.alpha"),
        vec![PlannedEffect::UpdateNativeField {
            binding: NativeBinding::new(
                NativeId::new("fake-native-1"),
                Revision::new("fake-rev-1"),
            ),
            field_id: "password".to_string(),
        }],
        vec!["password".to_string(), "username".to_string()],
        vec!["store-a".to_string(), "store-b".to_string()],
        4,
        9,
        ScopeEpoch(3),
        MappingVersion(1),
        PolicyVersion(1),
    )
}

/// Plan/approval contract: the digest is stable for an identical
/// plan, an approval verifies against exactly that digest, and any
/// drift (here: a changed field catalog) produces a different
/// digest the old approval does not verify against.
#[test]
fn plan_approval_binds_the_exact_digest() {
    let plan = sample_plan();
    let approval = PlanApproval {
        plan_id: "plan-1".to_string(),
        plan_digest: plan.digest(),
        approver: "fixture-reviewer".to_string(),
    };
    assert!(plan.verify_approval(&approval));
    assert_eq!(
        plan.digest(),
        sample_plan().digest(),
        "digest is deterministic"
    );
    assert!(!plan.exceeds_bounds());

    let drifted = Plan::new(
        "plan-1",
        LogicalId::new("item.alpha"),
        vec![PlannedEffect::UpdateNativeField {
            binding: NativeBinding::new(
                NativeId::new("fake-native-1"),
                Revision::new("fake-rev-1"),
            ),
            field_id: "password".to_string(),
        }],
        vec!["password".to_string()],
        vec!["store-a".to_string(), "store-b".to_string()],
        4,
        9,
        ScopeEpoch(3),
        MappingVersion(1),
        PolicyVersion(1),
    );
    assert_ne!(drifted.digest(), plan.digest());
    assert!(
        !drifted.verify_approval(&approval),
        "an approval must not survive plan drift"
    );
}
