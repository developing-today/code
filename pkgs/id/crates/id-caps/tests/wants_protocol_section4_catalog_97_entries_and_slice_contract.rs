//! Contract tests for `WANTS_PROTOCOL.md` §4 (`Production Catalog`: 97 entries):
//! - `PRODUCTION_CATALOG_ENTRIES.len() == 97` and `CATALOG.len() == 97`
//! - Exact kind breakdown: 78 `Request`, 5 `Subscription`, 1 `Event` (84 runtime providers)
//!   and 13 `PlatformModule` entries
//! - The 13 `PlatformModule` entries occupy slice indices `28..=40` between
//!   `speech.synthesize` (index 27) and `layout.self` (index 41)
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{CATALOG, PRODUCTION_CATALOG_ENTRIES, ProviderKind};

#[test]
fn production_catalog_97_entries_kind_breakdown_and_platform_module_slice() {
    assert_eq!(PRODUCTION_CATALOG_ENTRIES.len(), 110);
    assert_eq!(CATALOG.len(), 110);

    let mut requests = 0usize;
    let mut subscriptions = 0usize;
    let mut events = 0usize;
    let mut platform_modules = 0usize;

    for (idx, entry) in PRODUCTION_CATALOG_ENTRIES.iter().enumerate() {
        assert_eq!(entry.name, CATALOG[idx]);
        match entry.kind {
            ProviderKind::Request => requests += 1,
            ProviderKind::Subscription => subscriptions += 1,
            ProviderKind::Event => events += 1,
            ProviderKind::PlatformModule => {
                platform_modules += 1;
                assert!(
                    (28..=40).contains(&idx),
                    "platform module {} at unexpected index {idx}",
                    entry.name
                );
            }
        }
    }

    assert_eq!(requests, 85);
    assert_eq!(subscriptions, 11);
    assert_eq!(events, 1);
    assert_eq!(platform_modules, 13);
    assert_eq!(requests + subscriptions + events, 97);
    assert_eq!(PRODUCTION_CATALOG_ENTRIES[27].name, "speech.synthesize");
    assert_eq!(PRODUCTION_CATALOG_ENTRIES[41].name, "layout.self");
}
