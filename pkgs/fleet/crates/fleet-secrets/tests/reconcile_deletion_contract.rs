use fleet_secrets::model::{NativeBinding, NativeId, Observation, Revision, ScopeEpoch, ScopeId};
use fleet_secrets::reconcile::deletion::{
    DeletionInput, Disposition, Lifecycle, LogicalId, ObservedItem, PriorBinding, ProviderHealth,
    classify,
};

fn base_prior() -> PriorBinding {
    PriorBinding {
        logical_id: LogicalId::new("item-del-1"),
        binding: NativeBinding::new(NativeId::new("nat-del-1"), Revision::new("rev-1")),
        scope_id: ScopeId::new("vault-a"),
        scope_epoch: ScopeEpoch(1),
        lifecycle: Lifecycle::Live,
    }
}

#[test]
fn present_moved_and_unsupported_dispositions_are_exact() {
    let prior = base_prior();

    let present = classify(&DeletionInput {
        prior: prior.clone(),
        observation: Observation::Known(ObservedItem {
            binding: prior.binding.clone(),
            scope_id: ScopeId::new("vault-a"),
            scope_epoch: ScopeEpoch(1),
        }),
        health: ProviderHealth::Healthy,
        evidence: Vec::new(),
    });
    assert_eq!(present, Disposition::Present);

    let moved = classify(&DeletionInput {
        prior: prior.clone(),
        observation: Observation::Known(ObservedItem {
            binding: prior.binding.clone(),
            scope_id: ScopeId::new("vault-b"),
            scope_epoch: ScopeEpoch(2),
        }),
        health: ProviderHealth::Healthy,
        evidence: Vec::new(),
    });
    assert_eq!(
        moved,
        Disposition::Moved {
            scope_id: ScopeId::new("vault-b"),
            scope_epoch: ScopeEpoch(2),
        }
    );

    let untouched = classify(&DeletionInput {
        prior,
        observation: Observation::Unsupported,
        health: ProviderHealth::Healthy,
        evidence: Vec::new(),
    });
    assert_eq!(untouched, Disposition::Untouched);
}

#[test]
fn absence_without_evidence_never_confirms_deletion() {
    let out = classify(&DeletionInput {
        prior: base_prior(),
        observation: Observation::Absent,
        health: ProviderHealth::Healthy,
        evidence: Vec::new(),
    });
    assert!(matches!(out, Disposition::MissingUnverifiable(_)));
}
