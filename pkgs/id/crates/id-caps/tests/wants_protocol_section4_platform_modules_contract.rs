//! Contract tests for `WANTS_PROTOCOL.md` §4 (`Production Catalog` — `PlatformModule` entry set
//! and naming convention across `PRODUCTION_CATALOG_ENTRIES`):
//! - The 13 `ProviderKind::PlatformModule` entries match the exact ordered list:
//!   `AudioOut`, `Key`, `Screen`, `RocJson`, `RocGrid`, `RocCap`, `RocText`, `Term`, `Ui`,
//!   `Line`, `LayoutPure`, `Qr`, `Pdf`
//! - Every `PlatformModule` name starts with an uppercase ASCII letter and contains no `.`,
//!   while every non-`PlatformModule` entry starts with a lowercase ASCII letter
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{PRODUCTION_CATALOG_ENTRIES, ProviderKind};

#[test]
fn production_catalog_platform_modules_and_naming_convention() {
    let mut platform_modules = Vec::new();
    for entry in PRODUCTION_CATALOG_ENTRIES {
        let first = entry.name.as_bytes().first().copied();
        if entry.kind == ProviderKind::PlatformModule {
            assert!(
                first.is_some_and(|b| b.is_ascii_uppercase()) && !entry.name.contains('.'),
                "platform module must be PascalCase without dots: {}",
                entry.name
            );
            platform_modules.push(entry.name);
        } else {
            assert!(
                first.is_some_and(|b| b.is_ascii_lowercase()),
                "non-platform capability must start lowercase: {}",
                entry.name
            );
        }
    }

    assert_eq!(
        platform_modules,
        vec![
            "AudioOut",
            "Key",
            "Screen",
            "RocJson",
            "RocGrid",
            "RocCap",
            "RocText",
            "Term",
            "Ui",
            "Line",
            "LayoutPure",
            "Qr",
            "Pdf",
        ]
    );
}
