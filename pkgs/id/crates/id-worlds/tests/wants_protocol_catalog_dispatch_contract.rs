//! Contract tests pinning `id_worlds::world::WorldLimits` default capability
//! ceilings against `WANTS_PROTOCOL.md` Section 4 (`PRODUCTION_CATALOG_ENTRIES`
//! and `CLIENT_CATALOG_ENTRIES`).
//!
//! Drift-check anchor: `WANTS_PROTOCOL.md` (`## 4. Production Catalog`) vs
//! `pkgs/id/crates/id-caps/src/world_caps/catalog.rs`,
//! `pkgs/id/crates/id-worlds/src/world/mod.rs`, and
//! `pkgs/id/crates/id-worlds/src/world/actor/execution/requests.rs`.
//!
//! Refs #20792, #20785, #28216.

use std::collections::BTreeSet;

use id_worlds::world::WorldLimits;
use id_worlds::world_caps::{
    CLIENT_CATALOG_ENTRIES, DefaultCeiling, PRODUCTION_CATALOG_ENTRIES, ProviderKind, ProviderSide,
    Subscription, default_ceiling_names, is_sensor_cap,
};

#[test]
fn world_limits_default_server_caps_matches_wants_protocol_default_ceiling() {
    let limits = WorldLimits::default();
    assert_eq!(limits.min_tick_ms, 1000);
    assert!(!limits.grant_on_use);
    assert!(limits.http_fetch_hosts.is_empty());
    assert_eq!(limits.server_caps, default_ceiling_names());

    let expected_included: BTreeSet<String> = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .filter(|entry| entry.default_ceiling == DefaultCeiling::Included)
        .map(|entry| entry.name.to_owned())
        .collect();
    assert_eq!(limits.server_caps, expected_included);

    for entry in PRODUCTION_CATALOG_ENTRIES
        .iter()
        .filter(|entry| entry.default_ceiling == DefaultCeiling::Excluded)
    {
        assert!(!limits.server_caps.contains(entry.name));
    }

    for client_entry in CLIENT_CATALOG_ENTRIES {
        assert_eq!(client_entry.side, ProviderSide::Client);
        assert_eq!(client_entry.default_ceiling, DefaultCeiling::Excluded);
        assert!(!limits.server_caps.contains(client_entry.name));
    }
}

#[test]
fn production_catalog_counts_and_platform_module_slice_match_wants_protocol_section_4() {
    assert_eq!(PRODUCTION_CATALOG_ENTRIES.len(), 110);
    assert_eq!(CLIENT_CATALOG_ENTRIES.len(), 2);

    let platform_modules: Vec<&str> = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .filter(|entry| entry.kind == ProviderKind::PlatformModule)
        .map(|entry| entry.name)
        .collect();
    let runtime_providers: Vec<&str> = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .filter(|entry| entry.kind != ProviderKind::PlatformModule)
        .map(|entry| entry.name)
        .collect();

    assert_eq!(platform_modules.len(), 13);
    assert_eq!(runtime_providers.len(), 97);

    // WANTS_PROTOCOL.md Section 4 notes the 13 PlatformModule entries sit at slice indices 28..=40.
    for entry in &PRODUCTION_CATALOG_ENTRIES[28..=40] {
        assert_eq!(entry.kind, ProviderKind::PlatformModule);
    }

    let limits = WorldLimits::default();
    assert!(limits.server_caps.contains("terminal.sandboxed"));
    assert!(!limits.server_caps.contains("terminal.direct"));
}

#[test]
fn all_sensor_caps_are_excluded_from_world_limits_default_ceiling() {
    let limits = WorldLimits::default();
    let sensor_caps = [
        "loc.position",
        "loc.watch",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
    ];
    for cap in sensor_caps {
        assert!(is_sensor_cap(cap));
        assert!(!limits.server_caps.contains(cap));
    }
}

#[test]
fn subscription_parse_recognizes_host_armed_subscriptions_and_marks_unimplemented_catalog_subs_unknown()
 {
    assert_eq!(Subscription::parse("players"), Subscription::Players);
    assert_eq!(
        Subscription::parse("time.tick:1000"),
        Subscription::Tick(1000)
    );
    assert_eq!(
        Subscription::parse("loc.watch:5000"),
        Subscription::LocWatch(5000)
    );

    // Catalog-registered Subscription providers without a dedicated Subscription variant yet.
    assert_eq!(
        Subscription::parse("speech.capture"),
        Subscription::Unknown("speech.capture".to_owned())
    );
    assert_eq!(
        Subscription::parse("ipc.subscribe"),
        Subscription::Unknown("ipc.subscribe".to_owned())
    );
}
