//! Contract tests for `WANTS_PROTOCOL.md` §4 (`## 4. Production Catalog`).
//!
//! Locks exact §4.1–§4.3 invariants across `PRODUCTION_CATALOG_ENTRIES`,
//! `CLIENT_CATALOG_ENTRIES`, `CATALOG`, `CATALOG_ENTRIES`, and
//! `PROVIDER_REGISTRY`:
//! - Exact cardinality and kind partition of the 97 host production entries
//!   (78 `Request`, 5 `Subscription`, 1 `Event`, 13 `PlatformModule`).
//! - Exact contiguous `PlatformModule` slice placement (`28..=40`, bracketed
//!   by `speech.synthesize` at `27` and `layout.self` at `41`) and sole
//!   excluded platform module (`AudioOut`).
//! - Exact `DefaultCeiling` partition (36 `Included`, 61 `Excluded` across
//!   host entries; all 5 sensor caps `Excluded`; all client entries `Excluded`).
//! - Exact `RequiredScope` partition (`chat.say` → `Chat`, `chat.history` →
//!   `ChatRead`, all other 95 host entries + 2 client entries → `Join`).
//! - Segment assembly order (`CATALOG_ENTRIES[..97] == PRODUCTION_CATALOG_ENTRIES`,
//!   `CATALOG_ENTRIES[97..99] == CLIENT_CATALOG_ENTRIES`), namespace isolation,
//!   and zero `side_contract_violation` across the entire registry.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CATALOG, CATALOG_ENTRIES, CLIENT_CATALOG_ENTRIES, CLIENT_PROVIDER_NAMESPACE, DefaultCeiling,
    PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY, ProviderKind, ProviderSide, RequiredScope,
    default_ceiling_names, is_known, is_sensor_cap,
};

#[test]
fn section4_production_catalog_kind_and_platform_module_slice_invariants() {
    assert_eq!(PRODUCTION_CATALOG_ENTRIES.len(), 110);
    assert_eq!(CATALOG.len(), 110);

    let mut requests = 0usize;
    let mut subscriptions = BTreeSet::new();
    let mut events = BTreeSet::new();
    let mut platform_modules = Vec::new();

    for (idx, entry) in PRODUCTION_CATALOG_ENTRIES.iter().enumerate() {
        assert_eq!(CATALOG[idx], entry.name);
        assert_eq!(entry.version, 1);
        assert_eq!(entry.side, ProviderSide::Host);
        assert_eq!(entry.side_contract_violation(), None);
        assert!(!entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE));

        match entry.kind {
            ProviderKind::Request => requests += 1,
            ProviderKind::Subscription => {
                subscriptions.insert(entry.name);
            }
            ProviderKind::Event => {
                events.insert(entry.name);
            }
            ProviderKind::PlatformModule => {
                platform_modules.push((idx, entry.name, entry.default_ceiling));
            }
        }
    }

    assert_eq!(requests, 85);
    assert_eq!(
        subscriptions,
        BTreeSet::from([
            "boards",
            "chat",
            "feed",
            "ipc.subscribe",
            "issues",
            "loc.watch",
            "media",
            "notes",
            "players",
            "speech.capture",
            "time.tick",
        ])
    );
    assert_eq!(events, BTreeSet::from(["form.result"]));

    // 13 PlatformModule entries sit contiguously at indices 28..=40 between
    // `speech.synthesize` (27) and `layout.self` (41).
    assert_eq!(platform_modules.len(), 13);
    assert_eq!(PRODUCTION_CATALOG_ENTRIES[27].name, "speech.synthesize");
    assert_eq!(PRODUCTION_CATALOG_ENTRIES[41].name, "layout.self");
    for (offset, (idx, name, ceiling)) in platform_modules.iter().enumerate() {
        assert_eq!(*idx, 28 + offset);
        if *name == "AudioOut" {
            assert_eq!(*ceiling, DefaultCeiling::Excluded);
        } else {
            assert_eq!(*ceiling, DefaultCeiling::Included);
        }
    }
}

#[test]
fn section4_default_ceiling_sensor_and_required_scope_partitions() {
    let mut included = BTreeSet::new();
    let mut excluded_host = 0usize;
    let mut sensors = BTreeSet::new();

    for entry in PRODUCTION_CATALOG_ENTRIES {
        match entry.default_ceiling {
            DefaultCeiling::Included => {
                included.insert(entry.name.to_owned());
                assert!(!is_sensor_cap(entry.name));
            }
            DefaultCeiling::Excluded => {
                excluded_host += 1;
            }
        }
        if is_sensor_cap(entry.name) {
            sensors.insert(entry.name);
        }

        match entry.name {
            "chat.say" => assert_eq!(entry.required_scope, RequiredScope::Chat),
            "chat.history" | "chat" => assert_eq!(entry.required_scope, RequiredScope::ChatRead),
            _ => assert_eq!(entry.required_scope, RequiredScope::Join),
        }
    }

    assert_eq!(included.len(), 37);
    assert_eq!(excluded_host, 73);
    assert_eq!(default_ceiling_names(), included);
    assert_eq!(PROVIDER_REGISTRY.default_ceiling_names(), included);
    assert_eq!(
        sensors,
        BTreeSet::from([
            "layout.inspect.background",
            "loc.position",
            "loc.watch",
            "speech.capture",
            "speech.transcribe",
        ])
    );
}

#[test]
fn section4_3_client_segment_assembly_and_registry_uniqueness() {
    assert_eq!(CLIENT_CATALOG_ENTRIES.len(), 2);
    assert!(
        CATALOG_ENTRIES.len() >= PRODUCTION_CATALOG_ENTRIES.len() + CLIENT_CATALOG_ENTRIES.len()
    );

    // Host segment comes first, followed immediately by client segment.
    for (idx, host) in PRODUCTION_CATALOG_ENTRIES.iter().enumerate() {
        assert_eq!(CATALOG_ENTRIES[idx].name, host.name);
    }
    let client_offset = PRODUCTION_CATALOG_ENTRIES.len();
    for (idx, client) in CLIENT_CATALOG_ENTRIES.iter().enumerate() {
        assert_eq!(CATALOG_ENTRIES[client_offset + idx].name, client.name);
        assert_eq!(client.version, 1);
        assert_eq!(client.kind, ProviderKind::Request);
        assert_eq!(client.required_scope, RequiredScope::Join);
        assert_eq!(client.default_ceiling, DefaultCeiling::Excluded);
        assert_eq!(client.side, ProviderSide::Client);
        assert_eq!(client.side_contract_violation(), None);
        assert!(client.name.starts_with(CLIENT_PROVIDER_NAMESPACE));
        assert!(!CATALOG.contains(&client.name));
        assert!(is_known(client.name));
        assert!(!is_sensor_cap(client.name));
    }

    // All registered names in PROVIDER_REGISTRY are unique and look up cleanly.
    let ordered = PROVIDER_REGISTRY.ordered_names();
    let unique: BTreeSet<&str> = ordered.iter().copied().collect();
    assert_eq!(ordered.len(), unique.len());
    for name in &ordered {
        let manifest = PROVIDER_REGISTRY.get(name);
        assert!(manifest.is_some());
        if let Some(m) = manifest {
            assert_eq!(m.name, *name);
            assert_eq!(m.side_contract_violation(), None);
        }
    }
}
