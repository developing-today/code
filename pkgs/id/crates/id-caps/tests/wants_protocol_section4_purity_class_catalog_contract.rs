//! Contract tests locking `WANTS_PROTOCOL.md` Section 4 (`PRODUCTION_CATALOG_ENTRIES`
//! and `CLIENT_CATALOG_ENTRIES`) against structural purity classification
//! (`world_caps::purity`) and disclosure capability classes (`cap_class`).
//!
//! While `wants_protocol_section4_catalog_90_contract.rs`,
//! `wants_protocol_section4_ceiling_and_client_segment_contract.rs`, and
//! `wants_protocol_section4_registry_side_scope_schema_contract.rs` lock counts,
//! ceilings, scopes, and argument schemas, this test pins:
//! - Every production (97) and client (2) catalog entry maps to a known,
//!   non-`Unknown` `PurityClass` and a registered `CAP_CLASSES` entry;
//! - Exact 14-entry `PurityClass::Pure` / `PurityLevel::L1Pure` set and sole
//!   `PurityLevel::L5FetchImpure` (`http.fetch`) uniqueness across the catalog;
//! - Fail-closed `Unknown` / `UnscopedImpure` behavior for `"*"`, `"<unknown>"`,
//!   empty strings, and unregistered provider/class identifiers; and
//! - Exact 7-level `PurityLevel` lattice ordering, ordinals, and wire-name
//!   round-tripping.

use id_caps::cap_class::{
    CAP_CLASSES, CLASS_UNKNOWN, cap_class, is_known_cap_class, resolve_cap_class,
};
use id_caps::world_caps::{
    CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_NAME, ImpurityKind,
    PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY, PurityClass, PurityLevel,
};

#[test]
fn every_production_and_client_catalog_entry_has_known_purity_and_cap_class() {
    assert_eq!(PRODUCTION_CATALOG_ENTRIES.len(), 110);
    assert_eq!(CLIENT_CATALOG_ENTRIES.len(), 2);
    assert!(!CAP_CLASSES.is_empty());

    let mut pure_names: Vec<&'static str> = Vec::new();
    let mut l5_names: Vec<&'static str> = Vec::new();

    for manifest in PRODUCTION_CATALOG_ENTRIES
        .iter()
        .chain(CLIENT_CATALOG_ENTRIES.iter())
    {
        let purity = manifest.purity();
        assert_ne!(
            purity,
            PurityClass::Impure(ImpurityKind::Unknown),
            "catalog provider `{}` must not fall through to ImpurityKind::Unknown",
            manifest.name
        );
        assert_eq!(
            PROVIDER_REGISTRY.purity_for_name(manifest.name),
            purity,
            "registry purity_for_name mismatch for `{}`",
            manifest.name
        );

        let level = manifest.min_purity_level();
        assert_eq!(
            PROVIDER_REGISTRY.min_purity_level_for_name(manifest.name),
            level,
            "registry min_purity_level_for_name mismatch for `{}`",
            manifest.name
        );

        if purity.is_pure() {
            assert_eq!(
                purity.impurity_kind(),
                None,
                "pure provider `{}` must have no impurity kind",
                manifest.name
            );
            assert_eq!(
                level,
                PurityLevel::L1Pure,
                "pure provider `{}` must have min_purity_level L1Pure",
                manifest.name
            );
            pure_names.push(manifest.name);
        } else {
            assert!(
                purity.impurity_kind().is_some(),
                "impure provider `{}` must report an ImpurityKind",
                manifest.name
            );
            assert_ne!(
                level,
                PurityLevel::L1Pure,
                "impure provider `{}` must not report L1Pure",
                manifest.name
            );
        }

        if level == PurityLevel::L5FetchImpure {
            l5_names.push(manifest.name);
        }

        assert!(
            is_known_cap_class(manifest.class),
            "catalog provider `{}` references unknown cap_class `{}`",
            manifest.name,
            manifest.class
        );
        let resolved = manifest.cap_class();
        assert_eq!(resolved.id, manifest.class);
        assert!(!resolved.is_unknown());
        assert_eq!(
            PROVIDER_REGISTRY.class_for_name(manifest.name).id,
            manifest.class
        );
    }

    pure_names.sort_unstable();
    let mut expected_pure = vec![
        "Key",
        "LayoutPure",
        "Line",
        "Pdf",
        "Qr",
        "RocCap",
        "RocGrid",
        "RocJson",
        "RocText",
        "Screen",
        "Term",
        "Ui",
        "embed.slot",
        "layout.self",
    ];
    expected_pure.sort_unstable();
    assert_eq!(pure_names, expected_pure);
    assert_eq!(l5_names, vec!["http.fetch"]);

    // Client-side providers stay unscoped-impure with distinct impurity kinds.
    assert_eq!(
        PROVIDER_REGISTRY.purity_for_name(CLIENT_FILE_READ_NAME),
        PurityClass::Impure(ImpurityKind::AmbientRead)
    );
    assert_eq!(
        PROVIDER_REGISTRY.min_purity_level_for_name(CLIENT_FILE_READ_NAME),
        PurityLevel::UnscopedImpure
    );
    assert_eq!(
        PROVIDER_REGISTRY.purity_for_name(CLIENT_NOTIFY_NAME),
        PurityClass::Impure(ImpurityKind::ExternalIo)
    );
    assert_eq!(
        PROVIDER_REGISTRY.min_purity_level_for_name(CLIENT_NOTIFY_NAME),
        PurityLevel::UnscopedImpure
    );
}

#[test]
fn unregistered_wildcard_and_unknown_markers_fail_closed() {
    for marker in [
        "*",
        "<unknown>",
        "",
        "nonexistent.provider",
        "client.unknown",
    ] {
        assert_eq!(
            PROVIDER_REGISTRY.purity_for_name(marker),
            PurityClass::Impure(ImpurityKind::Unknown),
            "marker `{marker}` must fail closed to ImpurityKind::Unknown"
        );
        assert_eq!(
            PROVIDER_REGISTRY.min_purity_level_for_name(marker),
            PurityLevel::UnscopedImpure,
            "marker `{marker}` must fail closed to UnscopedImpure"
        );
        let class = PROVIDER_REGISTRY.class_for_name(marker);
        assert!(
            class.is_unknown(),
            "marker `{marker}` must resolve to unknown cap_class"
        );
        assert_eq!(class.id, CLASS_UNKNOWN);
    }

    assert!(cap_class("nonexistent.cap.class").is_none());
    assert!(resolve_cap_class("nonexistent.cap.class").is_unknown());
    assert_eq!(resolve_cap_class("nonexistent.cap.class").id, CLASS_UNKNOWN);
}

#[test]
fn purity_level_lattice_order_ordinals_and_wire_names_round_trip() {
    let ordered = [
        (PurityLevel::L1Pure, 1_u8, "pure"),
        (
            PurityLevel::L2ReproducibleWithDeps,
            2_u8,
            "reproducible_with_deps",
        ),
        (PurityLevel::L3JournalPure, 3_u8, "journal_pure"),
        (PurityLevel::L4GraphContained, 4_u8, "graph_contained"),
        (PurityLevel::L5FetchImpure, 5_u8, "fetch_impure"),
        (PurityLevel::L6GathererPipeline, 6_u8, "gatherer_pipeline"),
        (PurityLevel::UnscopedImpure, 7_u8, "unscoped_impure"),
    ];

    let mut prev: Option<PurityLevel> = None;
    for (level, expected_ordinal, expected_wire) in ordered {
        assert_eq!(level.ordinal(), expected_ordinal);
        assert_eq!(level.wire_name(), expected_wire);
        assert_eq!(format!("{level}"), expected_wire);
        assert_eq!(PurityLevel::from_wire_name(expected_wire), Some(level));
        if let Some(earlier) = prev {
            assert!(earlier < level);
        }
        prev = Some(level);
    }

    assert_eq!(PurityLevel::from_wire_name(""), None);
    assert_eq!(PurityLevel::from_wire_name("PURE"), None);
    assert_eq!(PurityLevel::from_wire_name("unknown"), None);
}
