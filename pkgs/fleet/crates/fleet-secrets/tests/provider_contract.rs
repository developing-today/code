use fleet_secrets::SecretValue;
use fleet_secrets::model::{FieldValue, GuardLevel, LogicalId, NativeId, Revision};
use fleet_secrets::provider::{FakeProvider, NativeUpdateRequest, ProviderError};

#[test]
fn provider_error_display_is_value_free_and_informative() {
    let nid = NativeId::new("nat-99");
    let e1 = ProviderError::Inaccessible {
        native_id: nid.clone(),
    };
    assert!(e1.to_string().contains("nat-99"));

    let e2 = ProviderError::RevisionMismatch {
        native_id: nid,
        expected: Revision::new("r1"),
        actual: Revision::new("r2"),
    };
    let msg = e2.to_string();
    assert!(msg.contains("r1") && msg.contains("r2"));

    let e3 = ProviderError::Unsupported {
        operation: "delete",
    };
    assert!(e3.to_string().contains("delete"));
}

#[test]
fn fake_provider_seed_and_guard_insufficient_rules() {
    let provider = FakeProvider::new(GuardLevel::AtomicPrecondition);
    let lid = LogicalId::new("db.password");
    let binding = provider.seed(
        lid.clone(),
        vec![(
            "password".to_string(),
            FieldValue::Present(SecretValue::from_resolved("pw1".to_string())),
        )],
    );

    assert_eq!(provider.logical_of(&binding.native_id), Some(lid));
    assert_eq!(
        provider.current_revision(&binding.native_id),
        Some(binding.revision.clone())
    );

    let unguarded_protected = NativeUpdateRequest {
        binding: binding.clone(),
        field_id: "password".to_string(),
        value: FieldValue::Present(SecretValue::from_resolved("pw2".to_string())),
        guard: GuardLevel::Unguarded,
    };
    assert!(unguarded_protected.guard_insufficient());

    let unguarded_empty = NativeUpdateRequest {
        binding,
        field_id: "notes".to_string(),
        value: FieldValue::Empty,
        guard: GuardLevel::Unguarded,
    };
    assert!(!unguarded_empty.guard_insufficient());
}
