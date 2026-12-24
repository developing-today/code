#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::composition_purity::{
    CapabilityProfile, CompositionLedgers, CompositionMode, ISOLATION_BOUNDARY_VIOLATION,
    PinnedPurityEnvelope, SlotCompositionSpec, build_ledgers, check_cross_boundary_call, evaluate,
    evaluate_dual_vector, evaluate_purity_regression_gate, evaluate_workspace_purity,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

#[test]
fn embed_vs_integrate_isolation_and_cross_boundary_checks() {
    let parent = CapabilityProfile::empty_pure();
    let child = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &BTreeSet::from(["chat.post".to_owned()]),
    );
    assert!(parent.is_pure());

    let embed = evaluate(CompositionMode::Embed, &parent, &child, &PROVIDER_REGISTRY);
    assert!(!embed.allow_direct_ipc);
    assert!(embed.unified.is_none());

    let integrate = evaluate(
        CompositionMode::Integrate,
        &parent,
        &child,
        &PROVIDER_REGISTRY,
    );
    assert!(integrate.allow_direct_ipc);
    assert!(integrate.unified.is_some());

    let err = check_cross_boundary_call(CompositionMode::Embed, "host", "slot-1", "chat.post")
        .unwrap_err();
    assert_eq!(err.code, ISOLATION_BOUNDARY_VIOLATION);
    assert_eq!(err.to_cap_error().code(), "cap_denied");
    check_cross_boundary_call(CompositionMode::Integrate, "host", "slot-1", "chat.post").unwrap();

    let isolated = build_ledgers(
        CompositionMode::Embed,
        &BTreeSet::new(),
        &BTreeSet::new(),
        &BTreeSet::new(),
    );
    assert!(matches!(isolated, CompositionLedgers::Isolated { .. }));
}

#[test]
fn dual_vector_workspace_envelope_and_regression_gate() {
    let host = CapabilityProfile::empty_pure();
    let child = CapabilityProfile::empty_pure();
    let shared = BTreeSet::from(["chan-1".to_owned()]);
    let vec = evaluate_dual_vector(
        CompositionMode::Embed,
        &host,
        &child,
        &shared,
        &PROVIDER_REGISTRY,
    );
    assert!(!vec.breaches.is_empty());

    let slot = SlotCompositionSpec {
        slot_id: "slot-a".to_owned(),
        app_id: "app-a".to_owned(),
        mode: CompositionMode::Embed,
        child_profile: child,
        shared_writable_channels: BTreeSet::new(),
    };
    let env = evaluate_workspace_purity(&host, std::slice::from_ref(&slot), &PROVIDER_REGISTRY);
    let pinned = PinnedPurityEnvelope::from_workspace(&env, false);
    let gate = evaluate_purity_regression_gate(&pinned, &host, &[slot], &PROVIDER_REGISTRY);
    assert!(gate.passed);
    assert!(gate.regressions.is_empty());
}
