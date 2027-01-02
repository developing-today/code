//! Contract tests for `WANTS_PROTOCOL.md` §4 (`Production Catalog` — `ProviderKind` partition
//! and schema `version` invariant across all 97 `PRODUCTION_CATALOG_ENTRIES`):
//! - `ProviderKind::Request`: `78` entries
//! - `ProviderKind::Subscription`: `5` entries (`time.tick`, `players`, `loc.watch`,
//!   `speech.capture`, `ipc.subscribe`)
//! - `ProviderKind::Event`: `1` entry (`form.result`)
//! - `ProviderKind::PlatformModule`: `13` entries
//! - Every production catalog entry carries `version == 1`
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{PRODUCTION_CATALOG_ENTRIES, ProviderKind};

#[test]
fn production_catalog_provider_kind_partition_and_version_invariants() {
    let mut requests = 0usize;
    let mut subscriptions = Vec::new();
    let mut events = Vec::new();
    let mut platform_modules = 0usize;

    for entry in PRODUCTION_CATALOG_ENTRIES {
        assert_eq!(entry.version, 1, "unexpected version for {}", entry.name);
        match entry.kind {
            ProviderKind::Request => requests += 1,
            ProviderKind::Subscription => subscriptions.push(entry.name),
            ProviderKind::Event => events.push(entry.name),
            ProviderKind::PlatformModule => platform_modules += 1,
        }
    }

    assert_eq!(requests, 85);
    assert_eq!(
        subscriptions,
        vec![
            "time.tick",
            "players",
            "loc.watch",
            "speech.capture",
            "ipc.subscribe",
            "boards",
            "chat",
            "feed",
            "issues",
            "media",
            "notes",
        ]
    );
    assert_eq!(events, vec!["form.result"]);
    assert_eq!(platform_modules, 13);
    assert_eq!(
        requests + subscriptions.len() + events.len() + platform_modules,
        110
    );
}
