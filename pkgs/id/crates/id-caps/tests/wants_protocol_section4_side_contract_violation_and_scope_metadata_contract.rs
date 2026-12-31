//! Contract tests for `WANTS_PROTOCOL.md` §4 (Production Catalog — §4.1, §4.2 & §4.3):
//! - Zero `ProviderManifest::side_contract_violation()` across every registered manifest in
//!   `CATALOG_ENTRIES`, with `version == 1` and non-empty `class`
//! - Exact diagnostic strings from `ProviderManifest::side_contract_violation()` for all three
//!   F13.7 namespace/ceiling violation modes
//! - `RequiredScope` assignments for `chat.say` (`Chat`), `chat.history` (`ChatRead`), and
//!   `Join`-scoped host/client providers
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{
    ArgumentSchema, CATALOG_ENTRIES, CLIENT_FILE_READ_MANIFEST, DefaultCeiling,
    PROVIDER_REGISTRY, ProviderKind, ProviderManifest, ProviderSide, RequiredScope,
};

#[test]
fn all_catalog_entries_satisfy_side_contract_version_and_nonempty_class() {
    for entry in CATALOG_ENTRIES {
        assert_eq!(
            entry.side_contract_violation(),
            None,
            "manifest {} violated side contract",
            entry.name
        );
        assert_eq!(entry.version, 1);
        assert!(!entry.class.is_empty());
    }
}

#[test]
fn side_contract_violation_detects_all_three_namespace_and_ceiling_breaches() {
    let client_outside_ns = ProviderManifest {
        name: "device.custom",
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::NotApplicable,
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        side: ProviderSide::Client,
        class: CLIENT_FILE_READ_MANIFEST.class,
    };
    assert_eq!(
        client_outside_ns.side_contract_violation(),
        Some("client-side provider name is outside the client. namespace")
    );

    let client_included_ceiling = ProviderManifest {
        name: "client.custom",
        default_ceiling: DefaultCeiling::Included,
        ..client_outside_ns
    };
    assert_eq!(
        client_included_ceiling.side_contract_violation(),
        Some("client-side provider must default to an excluded ceiling")
    );

    let host_in_client_ns = ProviderManifest {
        name: "client.squat",
        side: ProviderSide::Host,
        default_ceiling: DefaultCeiling::Excluded,
        ..client_outside_ns
    };
    assert_eq!(
        host_in_client_ns.side_contract_violation(),
        Some("host provider name squats in the reserved client. namespace")
    );
}

#[test]
fn required_scope_assignments_match_chat_and_join_contracts() {
    let cases = [
        ("chat.say", RequiredScope::Chat),
        ("chat.history", RequiredScope::ChatRead),
        ("time.now", RequiredScope::Join),
        ("client.file.read", RequiredScope::Join),
        ("client.notify", RequiredScope::Join),
    ];
    for (name, expected_scope) in cases {
        let manifest = PROVIDER_REGISTRY.get(name);
        assert!(manifest.is_some());
        if let Some(m) = manifest {
            assert_eq!(m.required_scope, expected_scope);
        }
    }
}
