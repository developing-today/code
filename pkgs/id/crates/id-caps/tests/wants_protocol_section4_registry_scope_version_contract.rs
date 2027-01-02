//! Contract tests pinning `WANTS_PROTOCOL.md` §4 registry views
//! (`ProviderRegistry`, `CATALOG`, `PRODUCTION_CATALOG_ENTRIES`,
//! `CLIENT_CATALOG_ENTRIES`), `RequiredScope` partitions, manifest version
//! uniformity, and `default_ceiling_from` / `default_ceiling_names` invariants.

use id_caps::world_caps::{
    CATALOG, CATALOG_ENTRIES, CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_NAME,
    DefaultCeiling, PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY, ProviderKind, ProviderRegistry,
    ProviderSide, RequiredScope, default_ceiling_from, default_ceiling_names,
};

#[test]
fn section4_required_scope_partition_and_uniform_manifest_version() {
    assert_eq!(PRODUCTION_CATALOG_ENTRIES.len(), 110);
    assert_eq!(CLIENT_CATALOG_ENTRIES.len(), 2);

    let mut chat_scope = Vec::new();
    let mut chat_read_scope = Vec::new();
    let mut join_scope_count = 0usize;

    for entry in PRODUCTION_CATALOG_ENTRIES {
        assert_eq!(
            entry.version, 1,
            "production manifest {} must remain at version 1",
            entry.name
        );
        assert_eq!(
            entry.side,
            ProviderSide::Host,
            "production manifest {} must execute on Host",
            entry.name
        );
        match entry.required_scope {
            RequiredScope::Join => join_scope_count += 1,
            RequiredScope::Chat => chat_scope.push(entry.name),
            RequiredScope::ChatRead => chat_read_scope.push(entry.name),
        }
    }

    assert_eq!(chat_scope, vec!["chat.say"]);
    assert_eq!(chat_read_scope, vec!["chat.history", "chat"]);
    assert_eq!(join_scope_count, 107);

    for entry in CLIENT_CATALOG_ENTRIES {
        assert_eq!(
            entry.version, 1,
            "client manifest {} must remain at version 1",
            entry.name
        );
        assert_eq!(entry.side, ProviderSide::Client);
        assert_eq!(entry.required_scope, RequiredScope::Join);
        assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
    }
}

#[test]
fn section4_provider_registry_views_preserve_legacy_catalog_prefix_and_uniqueness()
-> Result<(), &'static str> {
    assert_eq!(PROVIDER_REGISTRY.entries(), CATALOG_ENTRIES);
    assert_eq!(CATALOG.len(), 110);

    let ordered = PROVIDER_REGISTRY.ordered_names();
    assert!(ordered.len() >= 110);

    // First 110 entries in PROVIDER_REGISTRY must match legacy CATALOG verbatim.
    let Some(host_prefix) = ordered.get(..110) else {
        return Err("ordered_names must contain at least 110 host entries");
    };
    assert_eq!(host_prefix, CATALOG);

    // Immediately after the 110 production entries come the 2 client providers.
    let Some(client_segment) = ordered.get(110..112) else {
        return Err("ordered_names must include the 2 client entries at 110..112");
    };
    assert_eq!(client_segment, &[CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_NAME]);

    // catalog_names() must be a deduplicated set with cardinality equal to ordered_names().
    let name_set = PROVIDER_REGISTRY.catalog_names();
    assert_eq!(name_set.len(), ordered.len());
    for name in &ordered {
        assert!(name_set.contains(*name), "catalog_names missing {name}");
        assert!(
            PROVIDER_REGISTRY.get(name).is_some(),
            "PROVIDER_REGISTRY.get failed for {name}"
        );
    }
    assert!(PROVIDER_REGISTRY.get("nonexistent.capability").is_none());
    Ok(())
}

#[test]
fn section4_default_ceiling_counts_and_scoped_sub_registries() {
    let prod_registry = ProviderRegistry::new(PRODUCTION_CATALOG_ENTRIES);
    let client_registry = ProviderRegistry::new(CLIENT_CATALOG_ENTRIES);

    // Client providers never join any default ceiling by registration alone.
    assert!(client_registry.default_ceiling_names().is_empty());
    assert!(default_ceiling_from(CLIENT_CATALOG_ENTRIES).is_empty());

    // Process-wide default ceiling matches the production default ceiling exactly:
    // 25 runtime providers + 12 PlatformModules (AudioOut excluded) = 37 entries.
    let global_ceiling = default_ceiling_names();
    assert_eq!(global_ceiling, prod_registry.default_ceiling_names());
    assert_eq!(
        global_ceiling,
        default_ceiling_from(PRODUCTION_CATALOG_ENTRIES)
    );
    assert_eq!(global_ceiling.len(), 37);

    let mut included_runtime = 0usize;
    let mut included_platform_modules = 0usize;
    for entry in PRODUCTION_CATALOG_ENTRIES {
        if entry.default_ceiling == DefaultCeiling::Included {
            if entry.kind == ProviderKind::PlatformModule {
                included_platform_modules += 1;
            } else {
                included_runtime += 1;
            }
            assert!(
                global_ceiling.contains(entry.name),
                "included entry {} missing from default_ceiling_names()",
                entry.name
            );
        } else {
            assert!(
                !global_ceiling.contains(entry.name),
                "excluded entry {} leaked into default_ceiling_names()",
                entry.name
            );
        }
    }

    assert_eq!(included_runtime, 25);
    assert_eq!(included_platform_modules, 12);
    assert!(!global_ceiling.contains("AudioOut"));
    assert!(!global_ceiling.contains(CLIENT_FILE_READ_NAME));
    assert!(!global_ceiling.contains(CLIENT_NOTIFY_NAME));
}
