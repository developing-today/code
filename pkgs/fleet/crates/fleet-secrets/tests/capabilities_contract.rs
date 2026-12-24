use fleet_secrets::capabilities::{
    CapabilityCheck, ConfiguredScope, ProviderAction, ProviderCapabilities, ProviderIdentity,
    ProviderLimits,
};

#[test]
fn provider_action_vocabulary_and_write_classification() {
    assert_eq!(ProviderAction::ALL.len(), 7);
    let expected = [
        (ProviderAction::Read, "read", false),
        (ProviderAction::ListMetadata, "list-metadata", false),
        (ProviderAction::Create, "create", true),
        (ProviderAction::Update, "update", true),
        (ProviderAction::Delete, "delete", true),
        (ProviderAction::ExportPrivate, "export-private", true),
        (ProviderAction::Sign, "sign", true),
    ];
    for (action, name, is_write) in expected {
        assert_eq!(action.as_str(), name);
        assert_eq!(action.is_write_or_export(), is_write);
    }
}

#[test]
fn provider_identity_and_capability_check_distinguish_unsupported_from_scope() {
    let id = ProviderIdentity::new("fake-vault", Some("1.2.3".to_string()));
    assert_eq!(id.provider(), "fake-vault");
    assert_eq!(id.version(), Some("1.2.3"));

    let caps = ProviderCapabilities::new(
        id,
        [ProviderAction::Read, ProviderAction::Update],
        ProviderLimits::unreported(),
    );
    let read_only = ConfiguredScope::new(Some("ci-ro".to_string()), [ProviderAction::Read]);

    assert_eq!(
        caps.check(ProviderAction::Read, &read_only),
        CapabilityCheck::Supported
    );
    assert_eq!(
        caps.check(ProviderAction::Update, &read_only),
        CapabilityCheck::InsufficientScope {
            action: ProviderAction::Update,
        }
    );
    assert_eq!(
        caps.check(ProviderAction::Sign, &read_only),
        CapabilityCheck::Unsupported {
            action: ProviderAction::Sign,
        }
    );
}
