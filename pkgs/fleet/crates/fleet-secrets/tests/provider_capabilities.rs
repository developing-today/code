//! Capability-matrix oracle for the typed provider-operation
//! descriptors (#19788).
//!
//! Oracle: for every action in the vocabulary, the check outcome
//! is decided by two independent facts — the descriptor's declared
//! support and the configured scope's permission — and by nothing
//! else. Declared + permitted passes; undeclared fails as
//! unsupported; declared but outside scope fails as
//! insufficient-scope; neither failure touches a provider port
//! (proven against the fake provider's call trace below).

use fleet_secrets::capabilities::{
    CapabilityCheck, ConfiguredScope, ProviderAction, ProviderCapabilities, ProviderIdentity,
    ProviderLimits,
};
use fleet_secrets::model::{FieldValue, GuardLevel, LogicalId};
use fleet_secrets::provider::{FakeProvider, NativeUpdatePort};

fn identity() -> ProviderIdentity {
    ProviderIdentity::new("synthetic-provider", Some("1.2.3".to_string()))
}

fn descriptor(supported: &[ProviderAction]) -> ProviderCapabilities {
    ProviderCapabilities::new(
        identity(),
        supported.iter().copied(),
        ProviderLimits {
            max_value_bytes: Some(4096),
            max_secrets: None,
        },
    )
}

fn scope(permits: &[ProviderAction]) -> ConfiguredScope {
    ConfiguredScope::new(Some("synthetic-scope".to_string()), permits.iter().copied())
}

#[test]
fn capability_matrix_matches_declared_support_and_scope() {
    // Every combination of (declared?, permitted?) for every
    // action, against the two-fact oracle.
    for action in ProviderAction::ALL {
        for declared in [false, true] {
            for permitted in [false, true] {
                let one = [action];
                let none: [ProviderAction; 0] = [];
                let desc = descriptor(if declared { &one } else { &none });
                let sc = scope(if permitted { &one } else { &none });
                let expected = if !declared {
                    CapabilityCheck::Unsupported { action }
                } else if !permitted {
                    CapabilityCheck::InsufficientScope { action }
                } else {
                    CapabilityCheck::Supported
                };
                assert_eq!(
                    desc.check(action, &sc),
                    expected,
                    "action={} declared={declared} permitted={permitted}",
                    action.as_str()
                );
            }
        }
    }
}

#[test]
fn unsupported_wins_over_insufficient_scope() {
    // An action the provider cannot perform is unsupported even
    // when the scope would also refuse it: widening the scope can
    // never turn it into a scope problem.
    let desc = descriptor(&[ProviderAction::Read]);
    let sc = scope(&[ProviderAction::Read]);
    assert_eq!(
        desc.check(ProviderAction::Delete, &sc),
        CapabilityCheck::Unsupported {
            action: ProviderAction::Delete
        }
    );
}

#[test]
fn read_support_grants_no_write_export_or_signing_authority() {
    // The read-shaped descriptor under a scope that permits
    // everything: support is the binding constraint, and Read /
    // ListMetadata imply none of the other actions.
    let desc = ProviderCapabilities::read_only(identity(), ProviderLimits::unreported());
    let permissive = scope(&ProviderAction::ALL);
    assert_eq!(
        desc.check(ProviderAction::Read, &permissive),
        CapabilityCheck::Supported
    );
    assert_eq!(
        desc.check(ProviderAction::ListMetadata, &permissive),
        CapabilityCheck::Supported
    );
    for action in [
        ProviderAction::Create,
        ProviderAction::Update,
        ProviderAction::Delete,
        ProviderAction::ExportPrivate,
        ProviderAction::Sign,
    ] {
        assert!(action.is_write_or_export());
        assert_eq!(
            desc.check(action, &permissive),
            CapabilityCheck::Unsupported { action },
            "read support leaked authority for {}",
            action.as_str()
        );
    }
}

#[test]
fn read_only_scope_permits_get_and_list_only() {
    let sc = ConfiguredScope::read_only(Some("vault".to_string()));
    assert!(sc.permits(ProviderAction::Read));
    assert!(sc.permits(ProviderAction::ListMetadata));
    for action in ProviderAction::ALL {
        if action != ProviderAction::Read && action != ProviderAction::ListMetadata {
            assert!(
                !sc.permits(action),
                "read-only scope permits {}",
                action.as_str()
            );
        }
    }
}

#[test]
fn descriptor_reports_identity_actions_and_limits_without_credentials() {
    let desc = descriptor(&[ProviderAction::Read, ProviderAction::Update]);
    assert_eq!(desc.identity().provider(), "synthetic-provider");
    assert_eq!(desc.identity().version(), Some("1.2.3"));
    assert_eq!(desc.limits().max_value_bytes, Some(4096));
    assert_eq!(desc.limits().max_secrets, None);
    let reported: Vec<&str> = desc.supported_actions().map(|a| a.as_str()).collect();
    assert_eq!(reported, ["read", "update"]);
    // Golden tags are the stable report vocabulary.
    assert_eq!(ProviderAction::ListMetadata.as_str(), "list-metadata");
    assert_eq!(ProviderAction::ExportPrivate.as_str(), "export-private");
    assert_eq!(CapabilityCheck::Supported.tag(), "supported");
    assert_eq!(
        CapabilityCheck::Unsupported {
            action: ProviderAction::Sign
        }
        .tag(),
        "unsupported"
    );
    assert_eq!(
        CapabilityCheck::InsufficientScope {
            action: ProviderAction::Sign
        }
        .tag(),
        "insufficient-scope"
    );
}

#[test]
fn refused_checks_make_no_provider_call() {
    // The oracle's ordering proof: run both refusal classes
    // through the check first, and the fake provider's trace stays
    // empty — the refusals happened before any provider call. Only
    // the supported action reaches the port.
    let provider = FakeProvider::new(GuardLevel::Unguarded);
    let binding = provider.seed(
        LogicalId::new("synthetic-item"),
        vec![("value".to_string(), FieldValue::Empty)],
    );
    let desc = descriptor(&[ProviderAction::Read, ProviderAction::Update]);
    let read_scope = ConfiguredScope::read_only(None);

    // Unsupported: provider does not declare Delete.
    assert_eq!(
        desc.check(ProviderAction::Delete, &read_scope),
        CapabilityCheck::Unsupported {
            action: ProviderAction::Delete
        }
    );
    // Insufficient scope: provider supports Update, scope is
    // read-only.
    assert_eq!(
        desc.check(ProviderAction::Update, &read_scope),
        CapabilityCheck::InsufficientScope {
            action: ProviderAction::Update
        }
    );
    assert!(
        provider.trace().is_empty(),
        "a refused check touched the provider: {:?}",
        provider.trace()
    );

    // Supported: Read is declared and permitted, so the caller may
    // now make the provider call — and the trace shows exactly it.
    assert_eq!(
        desc.check(ProviderAction::Read, &read_scope),
        CapabilityCheck::Supported
    );
    let observed = provider
        .read_native_field(&binding.native_id, "value")
        .expect("fake read");
    assert_eq!(observed.tag(), "known");
    assert_eq!(provider.trace().len(), 1);
}
