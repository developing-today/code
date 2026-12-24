//! Contract and property tests for `id_caps::library_manifest` (`WANTS_PROTOCOL.md` drift audit).
//!
//! Pins the public contract of [`LibraryManifest`], [`LibraryKind`], [`BuildMode`],
//! [`PlatformRequirement`], [`SubtypeDecl`], [`AttachmentDecl`], and [`MigrationDecl`]:
//! - `LibraryKind` x `BuildMode` compatibility matrix (`#5969` §5) and `url-library` `source` requirement.
//! - Required root and child fields (`name`, `version`, `kind`, `build-mode`, `hash`, `license`)
//!   and fail-closed rejection of missing, empty-hash, duplicate, or unknown nodes.
//! - `platform` block validation against `PRODUCTION_CATALOG_ENTRIES`: exact names, no wildcards,
//!   no duplicates, exact optional `version` pins, and `is_pure()` / `is_structurally_pure()`.
//! - Structural parsing of `subtype`, `attach`, and `migrate` (including duplicate/empty `from` refusal).

use std::collections::BTreeSet;

use id_caps::library_manifest::{
    AttachmentDecl, BuildMode, LibraryKind, LibraryManifest, MigrationDecl, PlatformRequirement,
    SubtypeDecl,
};
use id_caps::world_caps::{PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY};
use proptest::prelude::*;

fn render_manifest(
    name: &str,
    version: &str,
    kind: &str,
    build_mode: &str,
    hash: &str,
    license: &str,
    extra: &str,
) -> String {
    format!(
        "library \"{name}\" version=\"{version}\" {{\n    kind \"{kind}\"\n    build-mode \"{build_mode}\"\n    hash \"{hash}\"\n    license \"{license}\"\n{extra}}}\n"
    )
}

fn arb_kind() -> impl Strategy<Value = LibraryKind> {
    prop_oneof![
        Just(LibraryKind::DllLibrary),
        Just(LibraryKind::SourceLibrary),
        Just(LibraryKind::UrlLibrary),
    ]
}

fn arb_build_mode() -> impl Strategy<Value = BuildMode> {
    prop_oneof![
        Just(BuildMode::Dll),
        Just(BuildMode::CompileIn),
        Just(BuildMode::Dual),
    ]
}

#[test]
fn kind_build_mode_compatibility_matrix_and_url_source_requirement() {
    let kinds = [
        LibraryKind::DllLibrary,
        LibraryKind::SourceLibrary,
        LibraryKind::UrlLibrary,
    ];
    let modes = [BuildMode::Dll, BuildMode::CompileIn, BuildMode::Dual];

    for kind in kinds {
        for mode in modes {
            let extra_with_source = if kind == LibraryKind::UrlLibrary {
                "    source url=\"https://example.invalid/lib.bin\"\n"
            } else {
                ""
            };
            let text = render_manifest(
                "matrix-lib",
                "1.0.0",
                kind.as_str(),
                mode.as_str(),
                "blake3:deadbeef",
                "MIT",
                extra_with_source,
            );
            let expected_ok = matches!(
                (kind, mode),
                (LibraryKind::DllLibrary, BuildMode::Dll | BuildMode::Dual)
                    | (
                        LibraryKind::SourceLibrary,
                        BuildMode::CompileIn | BuildMode::Dual
                    )
                    | (LibraryKind::UrlLibrary, _)
            );
            let parsed = LibraryManifest::parse(&text);
            assert_eq!(parsed.is_ok(), expected_ok);
            if let Ok(m) = parsed {
                assert_eq!(m.kind, kind);
                assert_eq!(m.build_mode, mode);
                assert!(m.is_pure());
                assert!(m.is_structurally_pure(&PROVIDER_REGISTRY));
                if kind == LibraryKind::UrlLibrary {
                    assert_eq!(
                        m.source_url.as_deref(),
                        Some("https://example.invalid/lib.bin")
                    );
                } else {
                    assert_eq!(m.source_url, None);
                }
            }
        }
    }

    // url-library without source node must fail closed.
    let missing_source = render_manifest(
        "url-no-src",
        "1.0.0",
        "url-library",
        "dll",
        "blake3:1234",
        "MIT",
        "",
    );
    assert!(LibraryManifest::parse(&missing_source).is_err());

    // Kind "world" is explicitly forbidden for libraries.
    let world_kind = render_manifest(
        "not-a-lib",
        "1.0.0",
        "world",
        "dll",
        "blake3:1234",
        "MIT",
        "",
    );
    assert!(LibraryManifest::parse(&world_kind).is_err());
}

#[test]
fn required_fields_duplicates_and_unknown_nodes_fail_closed() {
    let cases = [
        // Missing version property
        r#"library "a" { kind "dll-library"; build-mode "dll"; hash "blake3:1"; license "MIT" }"#,
        // Missing name argument
        r#"library version="1.0.0" { kind "dll-library"; build-mode "dll"; hash "blake3:1"; license "MIT" }"#,
        // Wrong root node name
        r#"world "a" version="1.0.0" { kind "dll-library"; build-mode "dll"; hash "blake3:1"; license "MIT" }"#,
        // Multiple top-level nodes
        r#"library "a" version="1.0.0" { kind "dll-library"; build-mode "dll"; hash "blake3:1"; license "MIT" }
library "b" version="1.0.0" { kind "dll-library"; build-mode "dll"; hash "blake3:1"; license "MIT" }"#,
        // Missing kind
        r#"library "a" version="1.0.0" { build-mode "dll"; hash "blake3:1"; license "MIT" }"#,
        // Missing build-mode
        r#"library "a" version="1.0.0" { kind "dll-library"; hash "blake3:1"; license "MIT" }"#,
        // Missing hash
        r#"library "a" version="1.0.0" { kind "dll-library"; build-mode "dll"; license "MIT" }"#,
        // Empty hash
        r#"library "a" version="1.0.0" { kind "dll-library"; build-mode "dll"; hash ""; license "MIT" }"#,
        // Missing license
        r#"library "a" version="1.0.0" { kind "dll-library"; build-mode "dll"; hash "blake3:1" }"#,
        // Duplicate kind
        r#"library "a" version="1.0.0" { kind "dll-library"; kind "dll-library"; build-mode "dll"; hash "blake3:1"; license "MIT" }"#,
        // Duplicate build-mode
        r#"library "a" version="1.0.0" { kind "dll-library"; build-mode "dll"; build-mode "dll"; hash "blake3:1"; license "MIT" }"#,
        // Duplicate hash
        r#"library "a" version="1.0.0" { kind "dll-library"; build-mode "dll"; hash "blake3:1"; hash "blake3:2"; license "MIT" }"#,
        // Duplicate license
        r#"library "a" version="1.0.0" { kind "dll-library"; build-mode "dll"; hash "blake3:1"; license "MIT"; license "Apache-2.0" }"#,
        // Duplicate platform block
        r#"library "a" version="1.0.0" { kind "dll-library"; build-mode "dll"; hash "blake3:1"; license "MIT"; platform {}; platform {} }"#,
        // Duplicate source node
        r#"library "a" version="1.0.0" { kind "url-library"; build-mode "dll"; hash "blake3:1"; license "MIT"; source url="https://a.invalid"; source url="https://b.invalid" }"#,
        // Unknown child node
        r#"library "a" version="1.0.0" { kind "dll-library"; build-mode "dll"; hash "blake3:1"; license "MIT"; extra "nope" }"#,
        // Bare identifier in argument position (missing =)
        r#"library "a" version="1.0.0" { kind "dll-library" stray; build-mode "dll"; hash "blake3:1"; license "MIT" }"#,
        // Unterminated block
        r#"library "a" version="1.0.0" { kind "dll-library"; build-mode "dll"; hash "blake3:1"; license "MIT""#,
    ];

    for bad in cases {
        assert!(LibraryManifest::parse(bad).is_err());
    }
}

#[test]
fn platform_block_enforces_catalog_membership_pins_wildcards_and_purity() {
    // Empty platform block is pure.
    let empty_plat = render_manifest(
        "empty-plat",
        "0.2.0",
        "source-library",
        "compile-in",
        "blake3:aaa",
        "MIT",
        "    platform {}\n",
    );
    let parsed_empty = LibraryManifest::parse(&empty_plat);
    assert!(parsed_empty.is_ok());
    if let Ok(m) = parsed_empty {
        assert!(m.is_pure());
        assert!(m.is_structurally_pure(&PROVIDER_REGISTRY));
        assert!(m.requirement_names().is_empty());
    }

    // Every production catalog entry must parse both unpinned and with its exact version pin,
    // and reject wrong/negative/non-integer pins.
    assert!(!PRODUCTION_CATALOG_ENTRIES.is_empty());
    for entry in PRODUCTION_CATALOG_ENTRIES {
        let extra = format!(
            "    platform {{\n        requires \"{}\" version={}\n    }}\n",
            entry.name, entry.version
        );
        let text = render_manifest(
            "cat-lib",
            "1.0.0",
            "source-library",
            "compile-in",
            "blake3:cat",
            "MIT",
            &extra,
        );
        let res = LibraryManifest::parse(&text);
        assert!(res.is_ok());
        if let Ok(m) = res {
            assert!(!m.is_pure());
            assert_eq!(m.requirement_names(), BTreeSet::from([entry.name]));
            assert_eq!(
                m.requirements,
                vec![PlatformRequirement {
                    name: entry.name.to_owned(),
                    version_pin: Some(entry.version),
                }]
            );
        }

        // Wrong version pin fails closed.
        let wrong_ver = format!(
            "    platform {{\n        requires \"{}\" version={}\n    }}\n",
            entry.name,
            entry.version.saturating_add(1)
        );
        let wrong_text = render_manifest(
            "cat-lib",
            "1.0.0",
            "source-library",
            "compile-in",
            "blake3:cat",
            "MIT",
            &wrong_ver,
        );
        assert!(LibraryManifest::parse(&wrong_text).is_err());
    }

    let first = PRODUCTION_CATALOG_ENTRIES[0].name;
    let bad_platform_blocks = [
        // Wildcard
        "    platform { requires \"records.*\" }\n".to_owned(),
        // Unknown entry
        "    platform { requires \"definitely.not.in.catalog\" }\n".to_owned(),
        // Duplicate requirement
        format!(
            "    platform {{\n        requires \"{first}\"\n        requires \"{first}\"\n    }}\n"
        ),
        // Unknown child inside platform block
        format!("    platform {{ allows \"{first}\" }}\n"),
        // Negative version pin
        format!("    platform {{ requires \"{first}\" version=-1 }}\n"),
        // String version pin instead of int
        format!("    platform {{ requires \"{first}\" version=\"1\" }}\n"),
    ];
    for extra in bad_platform_blocks {
        let text = render_manifest(
            "bad-plat",
            "1.0.0",
            "source-library",
            "compile-in",
            "blake3:bad",
            "MIT",
            &extra,
        );
        assert!(LibraryManifest::parse(&text).is_err());
    }

    // is_structurally_pure fails closed on an unknown requirement name.
    let manual_unknown = LibraryManifest {
        name: "unknown-req".to_owned(),
        version: "1.0.0".to_owned(),
        kind: LibraryKind::SourceLibrary,
        build_mode: BuildMode::CompileIn,
        hash: "blake3:u".to_owned(),
        license: "MIT".to_owned(),
        requirements: vec![PlatformRequirement {
            name: "unknown.capability.name".to_owned(),
            version_pin: None,
        }],
        subtypes: Vec::new(),
        attachments: Vec::new(),
        migrations: Vec::new(),
        source_url: None,
    };
    assert!(!manual_unknown.is_pure());
    assert!(!manual_unknown.is_structurally_pure(&PROVIDER_REGISTRY));
}

#[test]
fn structural_subtype_attach_migrate_and_comments_parse_cleanly() {
    let extra = r#"
    // Line comments and semicolon terminators are supported.
    subtype "chess/timed-game" version="2.0.0" hash="blake3:sub1"
    subtype "chess/basic"
    attach "genre:chess" mode="discover"
    attach "genre:board"
    migrate from="1.0.0"
    migrate from="1.1.0"
"#;
    let text = render_manifest(
        "chess-lib",
        "1.2.0",
        "source-library",
        "dual",
        "blake3:chess",
        "MIT OR Apache-2.0",
        extra,
    );
    let res = LibraryManifest::parse(&text);
    assert!(res.is_ok());
    let Ok(m) = res else {
        return;
    };
    assert_eq!(
        m.subtypes,
        vec![
            SubtypeDecl {
                name: "chess/timed-game".to_owned(),
                version: Some("2.0.0".to_owned()),
                hash: Some("blake3:sub1".to_owned()),
            },
            SubtypeDecl {
                name: "chess/basic".to_owned(),
                version: None,
                hash: None,
            },
        ]
    );
    assert_eq!(
        m.attachments,
        vec![
            AttachmentDecl {
                target: "genre:chess".to_owned(),
                mode: Some("discover".to_owned()),
            },
            AttachmentDecl {
                target: "genre:board".to_owned(),
                mode: None,
            },
        ]
    );
    assert_eq!(
        m.migrations,
        vec![
            MigrationDecl {
                from: "1.0.0".to_owned(),
            },
            MigrationDecl {
                from: "1.1.0".to_owned(),
            },
        ]
    );

    // Duplicate migrate from fails closed.
    let dup_mig = render_manifest(
        "dup-mig",
        "1.2.0",
        "dll-library",
        "dll",
        "blake3:m",
        "MIT",
        "    migrate from=\"1.0.0\"\n    migrate from=\"1.0.0\"\n",
    );
    assert!(LibraryManifest::parse(&dup_mig).is_err());

    // Empty migrate from fails closed.
    let empty_mig = render_manifest(
        "empty-mig",
        "1.2.0",
        "dll-library",
        "dll",
        "blake3:m",
        "MIT",
        "    migrate from=\"\"\n",
    );
    assert!(LibraryManifest::parse(&empty_mig).is_err());

    // Missing from property on migrate fails closed.
    let missing_mig = render_manifest(
        "missing-mig",
        "1.2.0",
        "dll-library",
        "dll",
        "blake3:m",
        "MIT",
        "    migrate\n",
    );
    assert!(LibraryManifest::parse(&missing_mig).is_err());
}

proptest! {
    #[test]
    fn prop_catalog_entry_unpinned_and_pinned_contract(
        idx in 0_usize..PRODUCTION_CATALOG_ENTRIES.len(),
        delta in 1_u32..100,
    ) {
        let entry = &PRODUCTION_CATALOG_ENTRIES[idx];

        let unpinned = render_manifest(
            "prop-lib",
            "1.0.0",
            "source-library",
            "compile-in",
            "blake3:prop",
            "MIT",
            &format!("    platform {{ requires \"{}\" }}\n", entry.name),
        );
        let parsed = LibraryManifest::parse(&unpinned);
        prop_assert!(parsed.is_ok());
        if let Ok(m) = parsed {
            prop_assert!(!m.is_pure());
            prop_assert_eq!(m.requirement_names(), BTreeSet::from([entry.name]));
            prop_assert_eq!(m.requirements.len(), 1);
            prop_assert_eq!(m.requirements[0].version_pin, None);
        }

        let pinned_bad = render_manifest(
            "prop-lib",
            "1.0.0",
            "source-library",
            "compile-in",
            "blake3:prop",
            "MIT",
            &format!(
                "    platform {{ requires \"{}\" version={} }}\n",
                entry.name,
                entry.version.saturating_add(delta)
            ),
        );
        prop_assert!(LibraryManifest::parse(&pinned_bad).is_err());
    }

    #[test]
    fn prop_kind_build_mode_and_source_matrix(
        kind in arb_kind(),
        mode in arb_build_mode(),
        include_source in any::<bool>(),
    ) {
        let extra = if include_source {
            "    source url=\"https://example.invalid/artifact\"\n"
        } else {
            ""
        };
        let text = render_manifest(
            "prop-matrix",
            "0.1.0",
            kind.as_str(),
            mode.as_str(),
            "blake3:0102",
            "Apache-2.0",
            extra,
        );
        let mode_agrees = matches!(
            (kind, mode),
            (LibraryKind::DllLibrary, BuildMode::Dll | BuildMode::Dual)
                | (LibraryKind::SourceLibrary, BuildMode::CompileIn | BuildMode::Dual)
                | (LibraryKind::UrlLibrary, _)
        );
        let source_ok = kind != LibraryKind::UrlLibrary || include_source;
        prop_assert_eq!(LibraryManifest::parse(&text).is_ok(), mode_agrees && source_ok);
    }

    #[test]
    fn prop_unknown_and_wildcard_requirements_fail_closed(
        slug in "[a-z][a-z0-9_]{1,12}",
        is_wildcard in any::<bool>(),
    ) {
        let req_name = if is_wildcard {
            format!("records.{slug}*")
        } else {
            format!("unknown_ns.{slug}")
        };
        let text = render_manifest(
            "prop-reject",
            "1.0.0",
            "dll-library",
            "dll",
            "blake3:rej",
            "MIT",
            &format!("    platform {{ requires \"{req_name}\" }}\n"),
        );
        prop_assert!(LibraryManifest::parse(&text).is_err());
    }

    #[test]
    fn prop_valid_metadata_roundtrips_pure_manifest(
        name in "[a-z][a-z0-9-]{1,16}",
        major in 0_u16..20,
        minor in 0_u16..50,
        patch in 0_u16..50,
        hex in "[0-9a-f]{8,16}",
    ) {
        let version = format!("{major}.{minor}.{patch}");
        let hash = format!("blake3:{hex}");
        let text = render_manifest(
            &name,
            &version,
            "source-library",
            "compile-in",
            &hash,
            "MIT",
            "",
        );
        let parsed = LibraryManifest::parse(&text);
        prop_assert!(parsed.is_ok());
        if let Ok(m) = parsed {
            prop_assert_eq!(m.name.clone(), name);
            prop_assert_eq!(m.version.clone(), version);
            prop_assert_eq!(m.hash.clone(), hash);
            prop_assert_eq!(m.license.clone(), "MIT");
            prop_assert!(m.is_pure());
            prop_assert!(m.is_structurally_pure(&PROVIDER_REGISTRY));
        }
    }
}
