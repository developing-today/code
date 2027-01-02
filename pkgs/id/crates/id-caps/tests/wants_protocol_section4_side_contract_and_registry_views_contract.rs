//! Contract tests pinning `WANTS_PROTOCOL.md` Section 4
//! (`## 4. Production Catalog`): F13.7 `ProviderManifest::side_contract_violation`
//! invariants across all `CATALOG_ENTRIES` plus synthetic violation branches,
//! `PROVIDER_REGISTRY` view consistency (`entries`, `ordered_names`,
//! `catalog_names`, `default_ceiling_names`, `default_ceiling_from`), and exact
//! runtime-vs-platform included/excluded counts (24 + 12 = 36 included; 60 + 1 =
//! 61 excluded).

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CATALOG, CATALOG_ENTRIES, CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_MANIFEST, DefaultCeiling,
    MAX_NAME_BYTES, PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY, ProviderKind,
    default_ceiling_from, default_ceiling_names,
};

#[test]
fn section_4_all_catalog_entries_satisfy_side_contract_and_unique_names() {
    let ordered = PROVIDER_REGISTRY.ordered_names();
    let unique = PROVIDER_REGISTRY.catalog_names();
    assert_eq!(ordered.len(), unique.len());
    assert_eq!(ordered.len(), CATALOG_ENTRIES.len());

    for entry in CATALOG_ENTRIES {
        assert_eq!(entry.version, 1);
        assert!(!entry.name.is_empty());
        assert!(entry.name.len() <= MAX_NAME_BYTES);
        assert_eq!(entry.side_contract_violation(), None);
    }

    let mut bad_client_ns = CLIENT_FILE_READ_MANIFEST;
    bad_client_ns.name = "host.spoof";
    assert_eq!(
        bad_client_ns.side_contract_violation(),
        Some("client-side provider name is outside the client. namespace")
    );

    let mut bad_client_ceiling = CLIENT_FILE_READ_MANIFEST;
    bad_client_ceiling.default_ceiling = DefaultCeiling::Included;
    assert_eq!(
        bad_client_ceiling.side_contract_violation(),
        Some("client-side provider must default to an excluded ceiling")
    );

    let mut bad_host_ns = PRODUCTION_CATALOG_ENTRIES[0];
    bad_host_ns.name = "client.squatter";
    assert_eq!(
        bad_host_ns.side_contract_violation(),
        Some("host provider name squats in the reserved client. namespace")
    );
}

#[test]
fn section_4_registry_views_and_default_ceiling_from_consistency() {
    assert_eq!(PROVIDER_REGISTRY.entries(), CATALOG_ENTRIES);

    let ordered = PROVIDER_REGISTRY.ordered_names();
    assert!(ordered.len() >= PRODUCTION_CATALOG_ENTRIES.len() + CLIENT_CATALOG_ENTRIES.len());
    assert_eq!(&ordered[..PRODUCTION_CATALOG_ENTRIES.len()], CATALOG);
    assert_eq!(
        &ordered[PRODUCTION_CATALOG_ENTRIES.len()
            ..PRODUCTION_CATALOG_ENTRIES.len() + CLIENT_CATALOG_ENTRIES.len()],
        &["client.file.read", "client.notify"]
    );

    assert_eq!(
        PROVIDER_REGISTRY.default_ceiling_names(),
        default_ceiling_names()
    );
    assert_eq!(
        default_ceiling_from(CLIENT_CATALOG_ENTRIES),
        BTreeSet::new()
    );
}

#[test]
fn section_4_production_catalog_included_and_excluded_exact_counts() {
    let mut runtime_included = 0usize;
    let mut runtime_excluded = 0usize;
    let mut platform_included = 0usize;
    let mut platform_excluded = 0usize;

    for entry in PRODUCTION_CATALOG_ENTRIES {
        match (entry.kind, entry.default_ceiling) {
            (ProviderKind::PlatformModule, DefaultCeiling::Included) => platform_included += 1,
            (ProviderKind::PlatformModule, DefaultCeiling::Excluded) => platform_excluded += 1,
            (_, DefaultCeiling::Included) => runtime_included += 1,
            (_, DefaultCeiling::Excluded) => runtime_excluded += 1,
        }
    }

    assert_eq!(runtime_included, 25);
    assert_eq!(runtime_excluded, 72);
    assert_eq!(platform_included, 12);
    assert_eq!(platform_excluded, 1);

    let prod_defaults = default_ceiling_from(PRODUCTION_CATALOG_ENTRIES);
    assert_eq!(prod_defaults.len(), 37);
    assert!(prod_defaults.contains("time.now"));
    assert!(prod_defaults.contains("embed.slot"));
    assert!(prod_defaults.contains("Pdf"));
    assert!(!prod_defaults.contains("AudioOut"));
    assert!(!prod_defaults.contains("http.fetch"));
}
