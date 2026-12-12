use fleet_secrets::model::{GuardLevel, NativeId};
use fleet_secrets::reconcile::guards::{GuardEvidence, OWNING_STEP, effective_guard};

#[test]
fn effective_guard_requires_matching_versioned_provider_primitive() {
    assert_eq!(OWNING_STEP, 4);

    let lease_only = [
        GuardEvidence::FleetLease {
            holder: "run-1".to_string(),
        },
        GuardEvidence::Readback {
            native_id: NativeId::new("nat-1"),
        },
    ];
    assert_eq!(
        effective_guard(
            GuardLevel::AtomicPrecondition,
            "native-update-in-place",
            &lease_only
        ),
        GuardLevel::Unguarded
    );

    let wrong_version = [GuardEvidence::ProviderPrimitive {
        level: GuardLevel::AtomicPrecondition,
        operation: "native-update-in-place".to_string(),
        evidence_version: 0,
    }];
    assert_eq!(
        effective_guard(
            GuardLevel::AtomicPrecondition,
            "native-update-in-place",
            &wrong_version
        ),
        GuardLevel::Unguarded
    );

    let valid = [GuardEvidence::ProviderPrimitive {
        level: GuardLevel::AtomicPrecondition,
        operation: "native-update-in-place".to_string(),
        evidence_version: 1,
    }];
    assert_eq!(
        effective_guard(
            GuardLevel::AtomicPrecondition,
            "native-update-in-place",
            &valid
        ),
        GuardLevel::AtomicPrecondition
    );
    assert_eq!(
        effective_guard(GuardLevel::AtomicPrecondition, "other-op", &valid),
        GuardLevel::Unguarded
    );
    assert_eq!(
        effective_guard(GuardLevel::Unguarded, "native-update-in-place", &valid),
        GuardLevel::Unguarded
    );
}
