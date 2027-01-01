//! Contract tests for `WANTS_PROTOCOL.md` §4.3 (`Client-Side and Feature-Gated Catalog
//! Segments` — `CLIENT_CATALOG_ENTRIES`):
//! - `CLIENT_PROVIDER_NAMESPACE == "client."`
//! - `CLIENT_CATALOG_ENTRIES` registers exactly 2 `ProviderSide::Client` request providers:
//!   `client.file.read` (`MAX_CLIENT_FILE_READ_BYTES == 32_768`) and
//!   `client.notify` (`MAX_CLIENT_NOTIFY_RESPONSE_BYTES == 1024`)
//! - Both use `RequiredScope::Join`, `DefaultCeiling::Excluded`, and are excluded from the
//!   legacy host `CATALOG` view
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{
    CATALOG, CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_NAME,
    CLIENT_PROVIDER_NAMESPACE, DefaultCeiling, MAX_CLIENT_FILE_READ_BYTES,
    MAX_CLIENT_NOTIFY_RESPONSE_BYTES, ProviderBound, ProviderKind, ProviderSide, RequiredScope,
};

#[test]
fn client_catalog_entries_match_section_4_3_spec_and_bounds() {
    assert_eq!(CLIENT_PROVIDER_NAMESPACE, "client.");
    assert_eq!(CLIENT_CATALOG_ENTRIES.len(), 2);
    assert_eq!(MAX_CLIENT_FILE_READ_BYTES, 32_768);
    assert_eq!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES, 1024);

    let expected = [
        (CLIENT_FILE_READ_NAME, MAX_CLIENT_FILE_READ_BYTES),
        (CLIENT_NOTIFY_NAME, MAX_CLIENT_NOTIFY_RESPONSE_BYTES),
    ];

    for (entry, (name, response_cap)) in CLIENT_CATALOG_ENTRIES.iter().zip(expected) {
        assert_eq!(entry.name, name);
        assert!(entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE));
        assert_eq!(entry.kind, ProviderKind::Request);
        assert_eq!(entry.side, ProviderSide::Client);
        assert_eq!(entry.required_scope, RequiredScope::Join);
        assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
        assert!(
            entry
                .bounds
                .contains(&ProviderBound::ResponseBytes(response_cap)),
            "{} must declare ResponseBytes({response_cap})",
            entry.name
        );
        assert!(
            !CATALOG.contains(&entry.name),
            "client provider {} must remain outside legacy host CATALOG",
            entry.name
        );
    }
}
