//! Property-based tests for [`id_caps::library_manifest`] (#5969, #5956, #5994, #10027, #12640).
//!
//! Producer batch `id-caps-library-manifest-164908z-v1` (Run 200).

use std::collections::BTreeSet;
use std::fmt::Write as _;

use id_caps::library_manifest::{
    AttachmentDecl, BuildMode, LibraryKind, LibraryManifest, MigrationDecl, PlatformRequirement,
    SubtypeDecl,
};
use id_caps::world_caps::{PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY};
use proptest::prelude::*;

const ALL_KINDS: &[LibraryKind] = &[
    LibraryKind::DllLibrary,
    LibraryKind::SourceLibrary,
    LibraryKind::UrlLibrary,
];

const ALL_MODES: &[BuildMode] = &[BuildMode::Dll, BuildMode::CompileIn, BuildMode::Dual];

struct ManifestSpec<'a> {
    name: &'a str,
    version: &'a str,
    kind: LibraryKind,
    mode: BuildMode,
    hash: &'a str,
    license: &'a str,
    source_url: Option<&'a str>,
    body_extra: &'a str,
}

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,12}"
}

fn arb_semver() -> impl Strategy<Value = String> {
    (0u16..20, 0u16..20, 0u16..20).prop_map(|(maj, min, pat)| format!("{maj}.{min}.{pat}"))
}

fn build_manifest_kdl(spec: &ManifestSpec<'_>) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "library \"{}\" version=\"{}\" {{",
        spec.name, spec.version
    );
    let _ = writeln!(out, "    kind \"{}\"", spec.kind.as_str());
    let _ = writeln!(out, "    build-mode \"{}\"", spec.mode.as_str());
    let _ = writeln!(out, "    hash \"{}\"", spec.hash);
    let _ = writeln!(out, "    license \"{}\"", spec.license);
    if let Some(url) = spec.source_url {
        let _ = writeln!(out, "    source url=\"{url}\"");
    }
    out.push_str(spec.body_extra);
    out.push_str("}\n");
    out
}

proptest! {
    #[test]
    fn prop_valid_manifest_parses_with_exact_catalog_requirements_and_pins(
        name in arb_ident(),
        version in arb_semver(),
        hash in "[0-9a-f]{4,24}",
        license in prop_oneof![
            Just("MIT".to_owned()),
            Just("Apache-2.0".to_owned()),
            Just("BSD-3-Clause".to_owned()),
        ],
        combo_idx in 0usize..7usize,
        req_picks in proptest::collection::vec((0usize..64usize, any::<bool>()), 0..=5),
        include_empty_platform in any::<bool>(),
    ) {
        let valid_combos = [
            (LibraryKind::DllLibrary, BuildMode::Dll, false),
            (LibraryKind::DllLibrary, BuildMode::Dual, false),
            (LibraryKind::SourceLibrary, BuildMode::CompileIn, false),
            (LibraryKind::SourceLibrary, BuildMode::Dual, false),
            (LibraryKind::UrlLibrary, BuildMode::Dll, true),
            (LibraryKind::UrlLibrary, BuildMode::CompileIn, true),
            (LibraryKind::UrlLibrary, BuildMode::Dual, true),
        ];
        let (kind, mode, needs_url) = valid_combos[combo_idx % valid_combos.len()];
        let source_url = needs_url.then_some("https://example.com/lib.tar.zst");

        let catalog_len = PRODUCTION_CATALOG_ENTRIES.len();
        prop_assume!(catalog_len > 0);

        let mut seen = BTreeSet::new();
        let mut chosen = Vec::new();
        for (raw_idx, pin_version) in req_picks {
            if let Some(entry) = PRODUCTION_CATALOG_ENTRIES.get(raw_idx % catalog_len)
                && seen.insert(entry.name)
            {
                chosen.push((entry, pin_version));
            }
        }

        let mut extra = String::new();
        if !chosen.is_empty() || include_empty_platform {
            extra.push_str("    platform {\n");
            for (entry, pin_version) in &chosen {
                if *pin_version {
                    let _ = writeln!(
                        extra,
                        "        requires \"{}\" version={}",
                        entry.name, entry.version
                    );
                } else {
                    let _ = writeln!(extra, "        requires \"{}\"", entry.name);
                }
            }
            extra.push_str("    }\n");
        }

        let full_hash = format!("blake3:{hash}");
        let kdl = build_manifest_kdl(&ManifestSpec {
            name: &name,
            version: &version,
            kind,
            mode,
            hash: &full_hash,
            license: &license,
            source_url,
            body_extra: &extra,
        });

        let parsed = LibraryManifest::parse(&kdl);
        prop_assert!(parsed.is_ok(), "expected valid manifest to parse: {:?}", parsed.err());
        if let Ok(m) = parsed {
            prop_assert_eq!(m.name.as_str(), name.as_str());
            prop_assert_eq!(m.version.as_str(), version.as_str());
            prop_assert_eq!(m.kind, kind);
            prop_assert_eq!(m.build_mode, mode);
            prop_assert_eq!(m.is_url_library(), kind == LibraryKind::UrlLibrary);
            prop_assert_eq!(m.source_url.as_deref(), source_url);
            prop_assert_eq!(m.is_pure(), chosen.is_empty());

            let expected_reqs: Vec<PlatformRequirement> = chosen
                .iter()
                .map(|(entry, pin)| PlatformRequirement {
                    name: entry.name.to_owned(),
                    version_pin: pin.then_some(entry.version),
                })
                .collect();
            prop_assert_eq!(&m.requirements, &expected_reqs);

            let expected_names: BTreeSet<&str> = chosen.iter().map(|(e, _)| e.name).collect();
            prop_assert_eq!(m.requirement_names(), expected_names);

            for (entry, pin) in &chosen {
                prop_assert!(m.requires(entry.name));
                prop_assert_eq!(m.pinned_version(entry.name), pin.then_some(entry.version));
                prop_assert_eq!(
                    m.requirements
                        .iter()
                        .find(|r| r.name == entry.name)
                        .map(PlatformRequirement::is_pinned),
                    Some(*pin)
                );
            }

            let expected_struct_pure = chosen
                .iter()
                .all(|(entry, _)| PROVIDER_REGISTRY.purity_for_name(entry.name).is_pure());
            prop_assert_eq!(m.is_structurally_pure(&PROVIDER_REGISTRY), expected_struct_pure);
        }
    }

    #[test]
    fn prop_kind_build_mode_matrix_and_url_library_source_rule(
        kind_idx in 0usize..3usize,
        mode_idx in 0usize..3usize,
        include_source_url in any::<bool>(),
        name in arb_ident(),
    ) {
        let kind = ALL_KINDS[kind_idx % ALL_KINDS.len()];
        let mode = ALL_MODES[mode_idx % ALL_MODES.len()];
        let url = include_source_url.then_some("https://example.com/pkg");
        let kdl = build_manifest_kdl(&ManifestSpec {
            name: &name,
            version: "1.0.0",
            kind,
            mode,
            hash: "blake3:abcd",
            license: "MIT",
            source_url: url,
            body_extra: "",
        });

        let agrees = matches!(
            (kind, mode),
            (LibraryKind::DllLibrary, BuildMode::Dll | BuildMode::Dual)
                | (LibraryKind::SourceLibrary, BuildMode::CompileIn | BuildMode::Dual)
                | (LibraryKind::UrlLibrary, _)
        );
        let expected_ok = agrees && (kind != LibraryKind::UrlLibrary || include_source_url);
        prop_assert_eq!(LibraryManifest::parse(&kdl).is_ok(), expected_ok);
    }

    #[test]
    fn prop_platform_block_rejects_unknown_wildcards_duplicates_and_wrong_pins(
        unknown_suffix in "[a-z0-9]{2,10}",
        entry_idx in 0usize..64usize,
        pin_delta in 1u32..=100u32,
        neg_pin in 1i64..=100i64,
    ) {
        let catalog_len = PRODUCTION_CATALOG_ENTRIES.len();
        prop_assume!(catalog_len > 0);
        let Some(entry) = PRODUCTION_CATALOG_ENTRIES.get(entry_idx % catalog_len) else {
            return Ok(());
        };

        let bad_cases = [
            format!("    platform {{\n        requires \"nonexistent.{unknown_suffix}\"\n    }}\n"),
            format!("    platform {{\n        requires \"{unknown_suffix}.*\"\n    }}\n"),
            "    platform {\n        requires \"*\"\n    }\n".to_owned(),
            format!(
                "    platform {{\n        requires \"{}\"\n        requires \"{}\"\n    }}\n",
                entry.name, entry.name
            ),
            format!(
                "    platform {{\n        requires \"{}\" version={}\n    }}\n",
                entry.name,
                entry.version.saturating_add(pin_delta)
            ),
            format!(
                "    platform {{\n        requires \"{}\" version=-{neg_pin}\n    }}\n",
                entry.name
            ),
        ];

        for extra in bad_cases {
            let kdl = build_manifest_kdl(&ManifestSpec {
                name: "bad-lib",
                version: "1.0.0",
                kind: LibraryKind::SourceLibrary,
                mode: BuildMode::CompileIn,
                hash: "blake3:1234",
                license: "MIT",
                source_url: None,
                body_extra: &extra,
            });
            prop_assert!(LibraryManifest::parse(&kdl).is_err());
        }
    }

    #[test]
    fn prop_subtypes_attachments_and_migrations_preserve_order_and_reject_invalid_migrate(
        subtype_names in proptest::collection::vec("[a-z]{2,8}/[a-z]{2,8}", 0..=3),
        attach_targets in proptest::collection::vec("[a-z]{2,6}:[a-z]{2,6}", 0..=3),
        migrate_versions in proptest::collection::btree_set(arb_semver(), 0..=4),
    ) {
        let mut extra = String::new();
        let mut expected_subtypes = Vec::new();
        for (i, sname) in subtype_names.iter().enumerate() {
            let ver = (i % 2 == 0).then(|| format!("1.{i}.0"));
            if let Some(v) = &ver {
                let _ = writeln!(extra, "    subtype \"{sname}\" version=\"{v}\"");
            } else {
                let _ = writeln!(extra, "    subtype \"{sname}\"");
            }
            expected_subtypes.push(SubtypeDecl {
                name: sname.clone(),
                version: ver,
                hash: None,
            });
        }

        let mut expected_attachments = Vec::new();
        for (i, target) in attach_targets.iter().enumerate() {
            let mode = (i % 2 == 1).then(|| "restrict".to_owned());
            if let Some(m) = &mode {
                let _ = writeln!(extra, "    attach \"{target}\" mode=\"{m}\"");
            } else {
                let _ = writeln!(extra, "    attach \"{target}\"");
            }
            expected_attachments.push(AttachmentDecl {
                target: target.clone(),
                mode,
            });
        }

        let ordered_migs: Vec<String> = migrate_versions.into_iter().collect();
        let expected_migrations: Vec<MigrationDecl> = ordered_migs
            .iter()
            .map(|from| MigrationDecl { from: from.clone() })
            .collect();
        for from in &ordered_migs {
            let _ = writeln!(extra, "    migrate from=\"{from}\"");
        }

        let kdl = build_manifest_kdl(&ManifestSpec {
            name: "meta-lib",
            version: "2.0.0",
            kind: LibraryKind::SourceLibrary,
            mode: BuildMode::CompileIn,
            hash: "blake3:beef",
            license: "MIT",
            source_url: None,
            body_extra: &extra,
        });
        let parsed = LibraryManifest::parse(&kdl);
        prop_assert!(parsed.is_ok());
        if let Ok(m) = parsed {
            prop_assert_eq!(&m.subtypes, &expected_subtypes);
            prop_assert_eq!(&m.attachments, &expected_attachments);
            prop_assert_eq!(&m.migrations, &expected_migrations);
            prop_assert_eq!(m.has_migrations(), !ordered_migs.is_empty());
            for from in &ordered_migs {
                prop_assert!(m.migrates_from(from));
            }
            prop_assert!(!m.migrates_from("999.999.999"));
        }

        if let Some(first_ver) = ordered_migs.first() {
            let dup_extra = format!(
                "    migrate from=\"{first_ver}\"\n    migrate from=\"{first_ver}\"\n"
            );
            let dup_kdl = build_manifest_kdl(&ManifestSpec {
                name: "meta-lib",
                version: "2.0.0",
                kind: LibraryKind::SourceLibrary,
                mode: BuildMode::CompileIn,
                hash: "blake3:beef",
                license: "MIT",
                source_url: None,
                body_extra: &dup_extra,
            });
            prop_assert!(LibraryManifest::parse(&dup_kdl).is_err());
        }

        let empty_mig_kdl = build_manifest_kdl(&ManifestSpec {
            name: "meta-lib",
            version: "2.0.0",
            kind: LibraryKind::SourceLibrary,
            mode: BuildMode::CompileIn,
            hash: "blake3:beef",
            license: "MIT",
            source_url: None,
            body_extra: "    migrate from=\"\"\n",
        });
        prop_assert!(LibraryManifest::parse(&empty_mig_kdl).is_err());
    }

    #[test]
    fn prop_missing_fields_empty_hash_unknown_nodes_and_duplicate_platform_fail_closed(
        name in arb_ident(),
        unknown_node in "[a-z]{4,10}",
    ) {
        prop_assume!(![
            "kind", "build-mode", "hash", "license", "platform", "subtype", "attach", "migrate",
            "source"
        ].contains(&unknown_node.as_str()));

        let empty_hash = build_manifest_kdl(&ManifestSpec {
            name: &name,
            version: "1.0.0",
            kind: LibraryKind::SourceLibrary,
            mode: BuildMode::CompileIn,
            hash: "",
            license: "MIT",
            source_url: None,
            body_extra: "",
        });
        prop_assert!(LibraryManifest::parse(&empty_hash).is_err());

        let unknown_child_body = format!("    {unknown_node} \"val\"\n");
        let unknown_child = build_manifest_kdl(&ManifestSpec {
            name: &name,
            version: "1.0.0",
            kind: LibraryKind::SourceLibrary,
            mode: BuildMode::CompileIn,
            hash: "blake3:cafe",
            license: "MIT",
            source_url: None,
            body_extra: &unknown_child_body,
        });
        prop_assert!(LibraryManifest::parse(&unknown_child).is_err());

        let dup_platform = build_manifest_kdl(&ManifestSpec {
            name: &name,
            version: "1.0.0",
            kind: LibraryKind::SourceLibrary,
            mode: BuildMode::CompileIn,
            hash: "blake3:cafe",
            license: "MIT",
            source_url: None,
            body_extra: "    platform {}\n    platform {}\n",
        });
        prop_assert!(LibraryManifest::parse(&dup_platform).is_err());

        let missing_version = format!(
            "library \"{name}\" {{\n    kind \"source-library\"\n    build-mode \"compile-in\"\n    hash \"blake3:cafe\"\n    license \"MIT\"\n}}\n"
        );
        prop_assert!(LibraryManifest::parse(&missing_version).is_err());
    }
}
