//! Property-based tests for `id_caps::library_resolution` (Run `145744z`).
//!
//! Covers `resolve_import` and `resolve_import_with_url_bytes`: DAG closure
//! deduplication and transitive requirement union, sorted output & version pin
//! merging vs. `PinConflict` refusal, `UnknownManifest` refusal, `Cycle`
//! detection and path closure naming, `declared_only` URL semantics, and
//! `UrlPinError` (`NotUrlImport`, `InvalidPin`, `DigestMismatch`) fail-closed
//! verification.
//!
//! Refs #5956, Refs #5969, Refs #10027.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest, PlatformRequirement};
use id_caps::library_resolution::{
    CheckedSurface, ImportRequest, ImportSource, ManifestRegistry, RegistryEntry,
    ResolutionOutcome, ResolutionRefusal, UrlPinError, resolve_import,
    resolve_import_with_url_bytes,
};
use proptest::prelude::*;

const REQ_POOL: &[&str] = &[
    "Ui",
    "Line",
    "RocJson",
    "RocText",
    "layout.self",
    "http.fetch",
    "time.now",
    "kv.get",
];

struct MapRegistry {
    entries: BTreeMap<String, (LibraryManifest, Vec<String>)>,
}

impl MapRegistry {
    fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
        }
    }

    fn insert(&mut self, hash: String, manifest: LibraryManifest, deps: Vec<String>) {
        self.entries.insert(hash, (manifest, deps));
    }
}

impl ManifestRegistry for MapRegistry {
    fn entry(&self, manifest_hash: &str) -> Option<RegistryEntry<'_>> {
        self.entries
            .get(manifest_hash)
            .map(|(manifest, deps)| RegistryEntry {
                manifest,
                dependencies: deps.as_slice(),
            })
    }
}

fn make_manifest(
    name: &str,
    hash: &str,
    requirements: Vec<PlatformRequirement>,
) -> LibraryManifest {
    LibraryManifest {
        name: name.to_owned(),
        version: String::from("1.0.0"),
        kind: LibraryKind::SourceLibrary,
        build_mode: BuildMode::CompileIn,
        hash: hash.to_owned(),
        license: String::from("MIT"),
        requirements,
        subtypes: Vec::new(),
        attachments: Vec::new(),
        migrations: Vec::new(),
        source_url: None,
    }
}

fn make_request(hash: &str, source: ImportSource) -> ImportRequest {
    ImportRequest {
        importing_world: String::from("world-145744z"),
        library_name: String::from("root-lib"),
        library_version: String::from("1.0.0"),
        manifest_hash: hash.to_owned(),
        source,
    }
}

proptest! {
    #[test]
    fn prop_dag_transitive_union_is_sorted_unique_and_merges_pins(
        root_reqs in proptest::collection::btree_map(0..REQ_POOL.len(), prop::option::of(1u32..=3u32), 0..=4),
        left_reqs in proptest::collection::btree_map(0..REQ_POOL.len(), prop::option::of(1u32..=3u32), 0..=4),
        right_reqs in proptest::collection::btree_map(0..REQ_POOL.len(), prop::option::of(1u32..=3u32), 0..=4),
        leaf_reqs in proptest::collection::btree_map(0..REQ_POOL.len(), prop::option::of(1u32..=3u32), 0..=4),
    ) {
        let to_reqs = |m: &BTreeMap<usize, Option<u32>>| -> Vec<PlatformRequirement> {
            m.iter()
                .map(|(idx, pin)| PlatformRequirement {
                    name: REQ_POOL[*idx].to_owned(),
                    version_pin: *pin,
                })
                .collect()
        };

        let mut reg = MapRegistry::new();
        reg.insert(
            String::from("h_leaf"),
            make_manifest("leaf", "h_leaf", to_reqs(&leaf_reqs)),
            Vec::new(),
        );
        reg.insert(
            String::from("h_left"),
            make_manifest("left", "h_left", to_reqs(&left_reqs)),
            vec![String::from("h_leaf")],
        );
        reg.insert(
            String::from("h_right"),
            make_manifest("right", "h_right", to_reqs(&right_reqs)),
            vec![String::from("h_leaf")],
        );
        reg.insert(
            String::from("h_root"),
            make_manifest("root", "h_root", to_reqs(&root_reqs)),
            vec![String::from("h_left"), String::from("h_right")],
        );

        let mut expected_pins: BTreeMap<String, BTreeSet<u32>> = BTreeMap::new();
        for map in [&root_reqs, &left_reqs, &right_reqs, &leaf_reqs] {
            for (idx, pin) in map {
                let entry = expected_pins.entry(REQ_POOL[*idx].to_owned()).or_default();
                if let Some(v) = pin {
                    entry.insert(*v);
                }
            }
        }
        let has_conflict = expected_pins.values().any(|pins| pins.len() > 1);

        let req = make_request("h_root", ImportSource::Registry);
        let record = resolve_import(&reg, &req, None);
        prop_assert!(!record.declared_only);
        prop_assert_eq!(record.closure_len(), 4);

        if has_conflict {
            prop_assert!(!record.is_resolved());
            prop_assert!(!record.is_pure());
            prop_assert!(record.transitive_requirements.is_empty());
            match record.refusal() {
                Some(ResolutionRefusal::PinConflict { name, pins }) => {
                    prop_assert!(expected_pins.get(name).is_some_and(|p| p.len() > 1));
                    prop_assert!(pins.len() > 1);
                    for pair in pins.windows(2) {
                        prop_assert!(pair[0] < pair[1]);
                    }
                }
                other => prop_assert!(false, "expected PinConflict, got {:?}", other),
            }
        } else {
            prop_assert!(record.is_resolved());
            prop_assert!(record.refusal().is_none());
            prop_assert_eq!(record.is_pure(), expected_pins.is_empty());
            prop_assert_eq!(record.transitive_requirements.len(), expected_pins.len());
            for pair in record.transitive_requirements.windows(2) {
                prop_assert!(pair[0].name < pair[1].name);
            }
            for (name, pins) in &expected_pins {
                prop_assert!(record.requires(name));
                prop_assert_eq!(record.pinned_version(name), pins.iter().next().copied());
            }
        }
    }

    #[test]
    fn prop_unknown_manifest_always_refuses_with_exact_hash(
        missing_hash in "missing-[a-f0-9]{8,16}",
        as_dep in any::<bool>(),
    ) {
        let mut reg = MapRegistry::new();
        let root_hash = if as_dep {
            reg.insert(
                String::from("h_root"),
                make_manifest("root", "h_root", Vec::new()),
                vec![missing_hash.clone()],
            );
            String::from("h_root")
        } else {
            missing_hash.clone()
        };

        let req = make_request(&root_hash, ImportSource::Upload);
        let record = resolve_import(&reg, &req, None);
        prop_assert!(!record.is_resolved());
        prop_assert!(record.transitive_requirements.is_empty());
        prop_assert_eq!(
            record.outcome,
            ResolutionOutcome::Refused(ResolutionRefusal::UnknownManifest {
                hash: missing_hash,
            })
        );
    }

    #[test]
    fn prop_cycle_refusal_starts_and_ends_at_repeated_node(
        chain_len in 1usize..=5usize,
    ) {
        let mut reg = MapRegistry::new();
        for idx in 0..chain_len {
            let hash = format!("h_{idx}");
            let next_hash = format!("h_{}", (idx + 1) % chain_len);
            let name = format!("lib_{idx}");
            reg.insert(hash.clone(), make_manifest(&name, &hash, Vec::new()), vec![next_hash]);
        }

        let req = make_request("h_0", ImportSource::Registry);
        let record = resolve_import(&reg, &req, None);
        prop_assert!(!record.is_resolved());
        prop_assert!(record.transitive_requirements.is_empty());
        match record.refusal() {
            Some(ResolutionRefusal::Cycle { cycle }) => {
                prop_assert_eq!(cycle.len(), chain_len + 1);
                prop_assert_eq!(cycle.first(), cycle.last());
                prop_assert_eq!(cycle.first().map(String::as_str), Some("lib_0 (h_0)"));
            }
            other => prop_assert!(false, "expected Cycle refusal, got {:?}", other),
        }
    }

    #[test]
    fn prop_url_import_sets_declared_only_until_bytes_verified(
        payload in proptest::collection::vec(any::<u8>(), 0..=128),
        flip_byte in any::<bool>(),
    ) {
        let digest = blake3::hash(&payload).to_hex();
        let pin = format!("blake3:{digest}");

        let mut reg = MapRegistry::new();
        reg.insert(
            pin.clone(),
            make_manifest(
                "url-lib",
                &pin,
                vec![PlatformRequirement {
                    name: String::from("Ui"),
                    version_pin: Some(1),
                }],
            ),
            Vec::new(),
        );

        let surface = Some(CheckedSurface {
            platform: String::from("web_html"),
            catalog_version: String::from("1.0.0"),
        });
        let req = make_request(
            &pin,
            ImportSource::Url {
                url: String::from("https://example.invalid/lib.tar"),
            },
        );

        let unverified = resolve_import(&reg, &req, surface.clone());
        prop_assert!(unverified.declared_only);
        prop_assert!(unverified.is_resolved());

        let mut check_bytes = payload;
        if flip_byte {
            if let Some(first) = check_bytes.first_mut() {
                *first ^= 0xFF;
            } else {
                check_bytes.push(0xAA);
            }
            let res = resolve_import_with_url_bytes(&reg, &req, surface, &check_bytes);
            prop_assert_eq!(res, Err(UrlPinError::DigestMismatch));
        } else {
            let res = resolve_import_with_url_bytes(&reg, &req, surface.clone(), &check_bytes);
            prop_assert!(res.is_ok());
            if let Ok(verified) = res {
                prop_assert!(!verified.declared_only);
                prop_assert!(verified.is_resolved());
                prop_assert_eq!(verified.checked_surface, surface);
                prop_assert!(verified.requires("Ui"));
                prop_assert_eq!(verified.pinned_version("Ui"), Some(1));
            }
        }
    }

    #[test]
    fn prop_resolve_import_with_url_bytes_rejects_non_url_and_bad_pins(
        bad_pin in "[A-Za-z0-9:_-]{0,40}",
        is_upload in any::<bool>(),
    ) {
        let reg = MapRegistry::new();
        let non_url_source = if is_upload {
            ImportSource::Upload
        } else {
            ImportSource::Registry
        };
        let non_url_req = make_request(&bad_pin, non_url_source);
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &non_url_req, None, b"bytes"),
            Err(UrlPinError::NotUrlImport)
        );

        // Any pin shorter than 71 chars ("blake3:" + 64 lowercase hex) is InvalidPin.
        let url_req = make_request(
            &bad_pin,
            ImportSource::Url {
                url: String::from("https://example.invalid/bad.tar"),
            },
        );
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &url_req, None, b"bytes"),
            Err(UrlPinError::InvalidPin)
        );
    }
}

#[test]
fn uppercase_blake3_pin_is_rejected_as_invalid_pin() {
    let reg = MapRegistry::new();
    let upper = blake3::hash(b"hello").to_hex().to_ascii_uppercase();
    let req = make_request(
        &format!("blake3:{upper}"),
        ImportSource::Url {
            url: String::from("https://example.invalid/upper.tar"),
        },
    );
    assert_eq!(
        resolve_import_with_url_bytes(&reg, &req, None, b"hello"),
        Err(UrlPinError::InvalidPin)
    );
}
