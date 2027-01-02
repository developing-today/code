//! Contract tests for `WANTS_PROTOCOL.md` Section 4:
//! `PROVIDER_REGISTRY` assembly, `ProviderManifest::side_contract_violation`,
//! `CLIENT_PROVIDER_NAMESPACE`, `RequiredScope` assignments, and default-ceiling isolation.

use std::collections::BTreeSet;

use id_caps::cap_class;
use id_caps::world_caps::{
    ArgumentSchema, CATALOG, CATALOG_ENTRIES, CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_MANIFEST,
    CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_MANIFEST, CLIENT_NOTIFY_NAME, CLIENT_PROVIDER_NAMESPACE,
    DefaultCeiling, MAX_CLIENT_FILE_READ_BYTES, MAX_CLIENT_NOTIFY_RESPONSE_BYTES,
    PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY, ProviderBound, ProviderKind, ProviderManifest,
    ProviderRegistry, ProviderSide, RequiredScope, catalog_names, default_ceiling_from,
    default_ceiling_names, is_known,
};

fn synthetic_manifest(
    name: &'static str,
    side: ProviderSide,
    default_ceiling: DefaultCeiling,
) -> ProviderManifest {
    ProviderManifest {
        name,
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(&[]),
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling,
        side,
        class: cap_class::CLASS_NONE,
    }
}

#[test]
fn provider_registry_assembly_preserves_host_then_client_order_and_legacy_view() {
    assert_eq!(PRODUCTION_CATALOG_ENTRIES.len(), 110);
    assert_eq!(CATALOG.len(), 110);
    assert_eq!(CLIENT_CATALOG_ENTRIES.len(), 2);
    assert!(CATALOG_ENTRIES.len() >= 112);
    assert_eq!(PROVIDER_REGISTRY.entries(), CATALOG_ENTRIES);

    // First 110 entries match PRODUCTION_CATALOG_ENTRIES and the legacy CATALOG view.
    for (idx, prod) in PRODUCTION_CATALOG_ENTRIES.iter().enumerate() {
        assert_eq!(CATALOG_ENTRIES[idx], *prod);
        assert_eq!(CATALOG[idx], prod.name);
        assert_eq!(prod.side, ProviderSide::Host);
        assert!(!prod.name.starts_with(CLIENT_PROVIDER_NAMESPACE));
    }

    // Legacy CATALOG view deliberately omits client-side providers.
    assert!(!CATALOG.contains(&CLIENT_FILE_READ_NAME));
    assert!(!CATALOG.contains(&CLIENT_NOTIFY_NAME));

    // Indices 110..112 are the two production client-side providers in declared order.
    assert_eq!(CATALOG_ENTRIES[110], CLIENT_FILE_READ_MANIFEST);
    assert_eq!(CATALOG_ENTRIES[111], CLIENT_NOTIFY_MANIFEST);
    assert_eq!(CLIENT_CATALOG_ENTRIES[0].name, "client.file.read");
    assert_eq!(CLIENT_CATALOG_ENTRIES[1].name, "client.notify");
    assert_eq!(CLIENT_PROVIDER_NAMESPACE, "client.");

    // Lookup and uniqueness invariants across the assembled registry.
    let ordered = PROVIDER_REGISTRY.ordered_names();
    assert_eq!(ordered.len(), CATALOG_ENTRIES.len());
    let name_set = PROVIDER_REGISTRY.catalog_names();
    assert_eq!(name_set.len(), ordered.len());
    assert_eq!(name_set, catalog_names());

    for entry in CATALOG_ENTRIES {
        assert_eq!(PROVIDER_REGISTRY.get(entry.name), Some(entry));
        assert!(is_known(entry.name));
    }
    assert_eq!(PROVIDER_REGISTRY.get("nonexistent.capability"), None);
    assert!(!is_known("nonexistent.capability"));
}

#[test]
fn side_contract_violation_passes_for_all_registered_and_rejects_invalid_manifests() {
    for entry in CATALOG_ENTRIES {
        assert_eq!(entry.side_contract_violation(), None);
    }

    let valid_client = synthetic_manifest(
        "client.example.read",
        ProviderSide::Client,
        DefaultCeiling::Excluded,
    );
    assert_eq!(valid_client.side_contract_violation(), None);

    let valid_host = synthetic_manifest(
        "host.example.read",
        ProviderSide::Host,
        DefaultCeiling::Included,
    );
    assert_eq!(valid_host.side_contract_violation(), None);

    let client_outside_namespace = synthetic_manifest(
        "example.read",
        ProviderSide::Client,
        DefaultCeiling::Excluded,
    );
    assert_eq!(
        client_outside_namespace.side_contract_violation(),
        Some("client-side provider name is outside the client. namespace")
    );

    let client_included_default = synthetic_manifest(
        "client.example.read",
        ProviderSide::Client,
        DefaultCeiling::Included,
    );
    assert_eq!(
        client_included_default.side_contract_violation(),
        Some("client-side provider must default to an excluded ceiling")
    );

    let host_squatting_client_ns = synthetic_manifest(
        "client.squat.read",
        ProviderSide::Host,
        DefaultCeiling::Excluded,
    );
    assert_eq!(
        host_squatting_client_ns.side_contract_violation(),
        Some("host provider name squats in the reserved client. namespace")
    );
}

#[test]
fn required_scope_assignments_match_section4_catalog_contract() {
    assert_eq!(
        PROVIDER_REGISTRY.get("chat.say").map(|m| m.required_scope),
        Some(RequiredScope::Chat)
    );
    assert_eq!(
        PROVIDER_REGISTRY
            .get("chat.history")
            .map(|m| m.required_scope),
        Some(RequiredScope::ChatRead)
    );

    let mut non_join: BTreeSet<&'static str> = BTreeSet::new();
    for entry in PRODUCTION_CATALOG_ENTRIES {
        if entry.required_scope != RequiredScope::Join {
            non_join.insert(entry.name);
        }
    }
    let expected_non_join: BTreeSet<&'static str> =
        ["chat.say", "chat.history", "chat"].into_iter().collect();
    assert_eq!(non_join, expected_non_join);

    for entry in CLIENT_CATALOG_ENTRIES {
        assert_eq!(entry.required_scope, RequiredScope::Join);
        assert_eq!(entry.kind, ProviderKind::Request);
        assert_eq!(entry.side, ProviderSide::Client);
        assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
    }
}

#[test]
fn production_kind_partition_platform_module_slice_and_default_ceiling_isolation() {
    let mut requests = 0usize;
    let mut subscriptions = 0usize;
    let mut events = 0usize;
    let mut platform_modules = 0usize;

    for (idx, entry) in PRODUCTION_CATALOG_ENTRIES.iter().enumerate() {
        match entry.kind {
            ProviderKind::Request => requests += 1,
            ProviderKind::Subscription => subscriptions += 1,
            ProviderKind::Event => events += 1,
            ProviderKind::PlatformModule => {
                assert!((28..=40).contains(&idx));
                platform_modules += 1;
            }
        }
    }

    assert_eq!(requests, 85);
    assert_eq!(subscriptions, 11);
    assert_eq!(events, 1);
    assert_eq!(requests + subscriptions + events, 97);
    assert_eq!(platform_modules, 13);

    // Slice boundaries documented in Section 4: 28..=40 between speech.synthesize and layout.self.
    assert_eq!(PRODUCTION_CATALOG_ENTRIES[27].name, "speech.synthesize");
    assert_eq!(PRODUCTION_CATALOG_ENTRIES[28].name, "AudioOut");
    assert_eq!(PRODUCTION_CATALOG_ENTRIES[40].name, "Pdf");
    assert_eq!(PRODUCTION_CATALOG_ENTRIES[41].name, "layout.self");

    // Default ceiling is strictly the 37 Included production entries; client and extra segments never widen it.
    let prod_default = default_ceiling_from(PRODUCTION_CATALOG_ENTRIES);
    assert_eq!(prod_default.len(), 37);
    assert_eq!(prod_default, default_ceiling_names());
    assert_eq!(prod_default, PROVIDER_REGISTRY.default_ceiling_names());
    assert!(!prod_default.contains(CLIENT_FILE_READ_NAME));
    assert!(!prod_default.contains(CLIENT_NOTIFY_NAME));

    // Custom registry view over CLIENT_CATALOG_ENTRIES alone yields an empty default ceiling.
    let client_only_registry = ProviderRegistry::new(CLIENT_CATALOG_ENTRIES);
    assert!(client_only_registry.default_ceiling_names().is_empty());

    // Client response bounds match Section 4.3 table.
    assert_eq!(MAX_CLIENT_FILE_READ_BYTES, 32_768);
    assert_eq!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES, 1024);
    assert!(
        CLIENT_FILE_READ_MANIFEST
            .bounds
            .contains(&ProviderBound::ResponseBytes(MAX_CLIENT_FILE_READ_BYTES))
    );
    assert!(
        CLIENT_NOTIFY_MANIFEST
            .bounds
            .contains(&ProviderBound::ResponseBytes(
                MAX_CLIENT_NOTIFY_RESPONSE_BYTES
            ))
    );
}
