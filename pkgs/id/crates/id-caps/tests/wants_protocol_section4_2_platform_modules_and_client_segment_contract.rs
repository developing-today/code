//! Contract tests for `WANTS_PROTOCOL.md` §4.2 (`Platform modules (13)`) and §4.3
//! (`Client-Side and Feature-Gated Catalog Segments`):
//! - All 13 `PlatformModule` entries at `PRODUCTION_CATALOG_ENTRIES[28..=40]` match the
//!   documented names and default ceilings (`AudioOut` Excluded; the remaining 12 Included)
//! - `CLIENT_CATALOG_ENTRIES` contains `client.file.read` and `client.notify`, both
//!   prefixed by `CLIENT_PROVIDER_NAMESPACE` (`"client."`), with `ProviderKind::Request`,
//!   `ProviderSide::Client`, `RequiredScope::Join`, and `DefaultCeiling::Excluded`
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{
    CLIENT_CATALOG_ENTRIES, CLIENT_PROVIDER_NAMESPACE, DefaultCeiling, PRODUCTION_CATALOG_ENTRIES,
    ProviderKind, ProviderSide, RequiredScope,
};

#[test]
fn platform_modules_and_client_catalog_segment_match_section_4_2_and_4_3() {
    let expected_modules = [
        ("AudioOut", DefaultCeiling::Excluded),
        ("Key", DefaultCeiling::Included),
        ("Screen", DefaultCeiling::Included),
        ("RocJson", DefaultCeiling::Included),
        ("RocGrid", DefaultCeiling::Included),
        ("RocCap", DefaultCeiling::Included),
        ("RocText", DefaultCeiling::Included),
        ("Term", DefaultCeiling::Included),
        ("Ui", DefaultCeiling::Included),
        ("Line", DefaultCeiling::Included),
        ("LayoutPure", DefaultCeiling::Included),
        ("Qr", DefaultCeiling::Included),
        ("Pdf", DefaultCeiling::Included),
    ];

    let slice = &PRODUCTION_CATALOG_ENTRIES[28..=40];
    assert_eq!(slice.len(), expected_modules.len());
    for (entry, (expected_name, expected_ceiling)) in slice.iter().zip(expected_modules) {
        assert_eq!(entry.name, expected_name);
        assert_eq!(entry.kind, ProviderKind::PlatformModule);
        assert_eq!(entry.default_ceiling, expected_ceiling);
    }

    assert_eq!(CLIENT_PROVIDER_NAMESPACE, "client.");
    let client_names: Vec<&str> = CLIENT_CATALOG_ENTRIES.iter().map(|m| m.name).collect();
    assert_eq!(client_names, vec!["client.file.read", "client.notify"]);
    for entry in CLIENT_CATALOG_ENTRIES {
        assert!(entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE));
        assert_eq!(entry.kind, ProviderKind::Request);
        assert_eq!(entry.side, ProviderSide::Client);
        assert_eq!(entry.required_scope, RequiredScope::Join);
        assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
    }
}
