//! Cross-module property-based tests for `library_resolution` and `pinned_deps`
//! (batch 20261227-034559z, Refs #4403, Refs #25105).

use std::collections::BTreeMap;

use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest, PlatformRequirement};
use id_caps::library_resolution::{
    CheckedSurface, ImportRequest, ImportSource, ManifestRegistry, RegistryEntry,
    ResolutionOutcome, ResolutionRefusal, UrlPinError, resolve_import,
    resolve_import_with_url_bytes,
};
use id_caps::pinned_deps::{
    MAX_DEP_NAME_BYTES, PinnedDepError, PinnedDeps, RequirementStatus, UrlImport,
};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use proptest::prelude::*;

#[derive(Debug, Default)]
struct MapRegistry {
    entries: BTreeMap<String, (LibraryManifest, Vec<String>)>,
}

impl ManifestRegistry for MapRegistry {
    fn entry(&self, manifest_hash: &str) -> Option<RegistryEntry<'_>> {
        self.entries
            .get(manifest_hash)
            .map(|(manifest, dependencies)| RegistryEntry {
                manifest,
                dependencies,
            })
    }
}

fn make_manifest(
    name: &str,
    hash: &str,
    kind: LibraryKind,
    reqs: Vec<PlatformRequirement>,
    source_url: Option<String>,
) -> LibraryManifest {
    LibraryManifest {
        name: name.to_owned(),
        version: "1.0.0".to_owned(),
        kind,
        build_mode: BuildMode::CompileIn,
        hash: hash.to_owned(),
        license: "MIT".to_owned(),
        requirements: reqs,
        subtypes: Vec::new(),
        attachments: Vec::new(),
        migrations: Vec::new(),
        source_url,
    }
}

fn blake3_pin(bytes: &[u8]) -> String {
    format!("blake3:{}", blake3::hash(bytes).to_hex())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// URL imports stay declared-only before byte verification in both
    /// `library_resolution::resolve_import` and `pinned_deps::UrlImport`,
    /// and transition to verified only when the exact payload bytes match.
    #[test]
    fn url_import_verification_agrees_across_resolution_and_pinned_deps(
        payload in proptest::collection::vec(any::<u8>(), 1..96),
        tamper_byte in any::<u8>(),
        slug in "[a-z][a-z0-9_-]{1,12}",
    ) {
        let mut tampered = payload.clone();
        tampered[0] = payload[0].wrapping_add(if tamper_byte == 0 { 1 } else { tamper_byte });

        let url = format!("https://example.invalid/{slug}.lib");
        let b3_pin = blake3_pin(&payload);
        let Ok(cid) = ContentId::of_bytes(HashProfile::RawBlake3_256, &payload) else {
            return Err(TestCaseError::fail("ContentId::of_bytes failed"));
        };
        let cid_text = cid.to_string();

        let mut reg = MapRegistry::default();
        reg.entries.insert(
            b3_pin.clone(),
            (
                make_manifest(
                    &slug,
                    &b3_pin,
                    LibraryKind::UrlLibrary,
                    Vec::new(),
                    Some(url.clone()),
                ),
                Vec::new(),
            ),
        );

        let req = ImportRequest {
            importing_world: "world-a".to_owned(),
            library_name: slug.clone(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: b3_pin,
            source: ImportSource::Url { url: url.clone() },
        };
        let surface = Some(CheckedSurface {
            platform: "roc-world".to_owned(),
            catalog_version: "v1".to_owned(),
        });

        let unverified = resolve_import(&reg, &req, surface.clone());
        prop_assert!(unverified.is_resolved());
        prop_assert!(unverified.declared_only);
        prop_assert!(unverified.is_pure());

        let Ok(mut url_import) = UrlImport::new(&url, &cid_text) else {
            return Err(TestCaseError::fail("UrlImport::new rejected valid ContentId"));
        };
        prop_assert_eq!(url_import.status(), RequirementStatus::DeclaredNotChecked);

        let dispatch = ProfileDispatch::default();
        prop_assert!(matches!(
            resolve_import_with_url_bytes(&reg, &req, surface.clone(), &tampered),
            Err(UrlPinError::DigestMismatch)
        ));
        prop_assert!(
            matches!(
                url_import.verify(&dispatch, &tampered),
                Err(PinnedDepError::Mismatch { .. })
            ),
            "expected Mismatch"
        );
        prop_assert_eq!(url_import.status(), RequirementStatus::DeclaredNotChecked);

        let Ok(verified_rec) = resolve_import_with_url_bytes(&reg, &req, surface, &payload) else {
            return Err(TestCaseError::fail("resolve_import_with_url_bytes rejected matching bytes"));
        };
        prop_assert!(verified_rec.is_resolved());
        prop_assert!(!verified_rec.declared_only);
        prop_assert_eq!(verified_rec.closure_len(), 1);

        prop_assert!(url_import.verify(&dispatch, &payload).is_ok());
        prop_assert_eq!(url_import.status(), RequirementStatus::Verified);
    }

    /// `PinnedDeps::verify` early-cutoff `closure_key` is deterministic and
    /// changes whenever either the program digest or a pinned dependency changes,
    /// while `DepRead` serves only verified pins.
    #[test]
    fn pinned_deps_closure_key_and_dep_read_isolation(
        prog_a in proptest::collection::vec(any::<u8>(), 1..48),
        dep_bytes in proptest::collection::vec(any::<u8>(), 1..48),
        other_bytes in proptest::collection::vec(any::<u8>(), 1..48),
        dep_name in "[a-z][a-z0-9_-]{1,16}",
    ) {
        prop_assume!(dep_bytes != other_bytes);
        let mut prog_b = prog_a.clone();
        prog_b[0] = prog_b[0].wrapping_add(1);

        let Ok(cid_prog_a) = ContentId::of_bytes(HashProfile::RawBlake3_256, &prog_a) else {
            return Err(TestCaseError::fail("cid_prog_a failed"));
        };
        let Ok(cid_prog_b) = ContentId::of_bytes(HashProfile::RawBlake3_256, &prog_b) else {
            return Err(TestCaseError::fail("cid_prog_b failed"));
        };
        let Ok(cid_dep) = ContentId::of_bytes(HashProfile::RawBlake3_256, &dep_bytes) else {
            return Err(TestCaseError::fail("cid_dep failed"));
        };
        let Ok(cid_other) = ContentId::of_bytes(HashProfile::RawBlake3_256, &other_bytes) else {
            return Err(TestCaseError::fail("cid_other failed"));
        };

        let Ok(deps) = PinnedDeps::new([(dep_name.clone(), cid_dep.clone())]) else {
            return Err(TestCaseError::fail("PinnedDeps::new failed"));
        };
        let dispatch = ProfileDispatch::default();
        let fetch = |d: &ContentId| {
            if *d == cid_dep {
                Some(dep_bytes.clone())
            } else {
                None
            }
        };

        let Ok(c1) = deps.verify(&cid_prog_a, &dispatch, fetch) else {
            return Err(TestCaseError::fail("verify c1 failed"));
        };
        let Ok(c2) = deps.verify(&cid_prog_a, &dispatch, fetch) else {
            return Err(TestCaseError::fail("verify c2 failed"));
        };
        let Ok(c3) = deps.verify(&cid_prog_b, &dispatch, fetch) else {
            return Err(TestCaseError::fail("verify c3 failed"));
        };

        prop_assert_eq!(c1.closure_key(), c2.closure_key());
        prop_assert_ne!(c1.closure_key(), c3.closure_key());
        let reader = c1.dep_read();
        prop_assert_eq!(reader.by_name(&dep_name), Some(dep_bytes.as_slice()));
        prop_assert_eq!(reader.by_digest(&cid_dep), Some(dep_bytes.as_slice()));
        prop_assert_eq!(reader.by_digest(&cid_other), None);
        prop_assert_eq!(reader.by_name("unpinned-ambient-dep"), None);
    }

    /// Dependency cycles and conflicting catalog pins are refused explicitly
    /// by `resolve_import`, and oversized dependency names are rejected by
    /// `PinnedDeps::new`.
    #[test]
    fn resolution_refuses_cycles_and_pin_conflicts_and_pinned_deps_bounds_names(
        pin_a in 1u32..50,
        pin_delta in 1u32..50,
        extra_len in 1usize..32,
    ) {
        let pin_b = pin_a + pin_delta;
        let mut reg = MapRegistry::default();
        reg.entries.insert(
            "h-a".to_owned(),
            (
                make_manifest("lib-a", "h-a", LibraryKind::SourceLibrary, Vec::new(), None),
                vec!["h-b".to_owned()],
            ),
        );
        reg.entries.insert(
            "h-b".to_owned(),
            (
                make_manifest("lib-b", "h-b", LibraryKind::SourceLibrary, Vec::new(), None),
                vec!["h-a".to_owned()],
            ),
        );
        let cycle_req = ImportRequest {
            importing_world: "world-c".to_owned(),
            library_name: "lib-a".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: "h-a".to_owned(),
            source: ImportSource::Registry,
        };
        let cycle_rec = resolve_import(&reg, &cycle_req, None);
        prop_assert!(!cycle_rec.is_resolved());
        prop_assert!(
            matches!(
                cycle_rec.outcome,
                ResolutionOutcome::Refused(ResolutionRefusal::Cycle { .. })
            ),
            "expected Refused Cycle"
        );

        let mut conflict_reg = MapRegistry::default();
        conflict_reg.entries.insert(
            "h-root".to_owned(),
            (
                make_manifest(
                    "root",
                    "h-root",
                    LibraryKind::SourceLibrary,
                    vec![PlatformRequirement {
                        name: "clock".to_owned(),
                        version_pin: Some(pin_a),
                    }],
                    None,
                ),
                vec!["h-child".to_owned()],
            ),
        );
        conflict_reg.entries.insert(
            "h-child".to_owned(),
            (
                make_manifest(
                    "child",
                    "h-child",
                    LibraryKind::SourceLibrary,
                    vec![PlatformRequirement {
                        name: "clock".to_owned(),
                        version_pin: Some(pin_b),
                    }],
                    None,
                ),
                Vec::new(),
            ),
        );
        let conflict_req = ImportRequest {
            importing_world: "world-c".to_owned(),
            library_name: "root".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: "h-root".to_owned(),
            source: ImportSource::Upload,
        };
        let conflict_rec = resolve_import(&conflict_reg, &conflict_req, None);
        prop_assert_eq!(
            conflict_rec.refusal(),
            Some(&ResolutionRefusal::PinConflict {
                name: "clock".to_owned(),
                pins: vec![pin_a, pin_b],
            })
        );

        let Ok(cid) = ContentId::of_bytes(HashProfile::RawBlake3_256, b"x") else {
            return Err(TestCaseError::fail("cid failed"));
        };
        let long_name = "a".repeat(MAX_DEP_NAME_BYTES + extra_len);
        prop_assert_eq!(
            PinnedDeps::new([(long_name, cid)]),
            Err(PinnedDepError::BadName)
        );
    }
}
