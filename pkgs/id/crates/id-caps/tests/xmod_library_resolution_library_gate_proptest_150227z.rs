//! Cross-module property-based tests for `library_resolution` and `library_gate`.
//!
//! Producer run: 2026-12-26T15:02:27Z (2026-12-26T09:02:27-06:00 America/Chicago)
//! Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! Seed: Gemini|2026-12-26T15:02:27Z|2026-12-26T09:02:27-06:00
//! Refs #4403, Refs #25105

use std::collections::{BTreeSet, HashMap};

use id_caps::library_gate::{GateInputs, GateOutcome, GateSubreason, check_import};
use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest, PlatformRequirement};
use id_caps::library_resolution::{
    CheckedSurface, ImportRequest, ImportSource, ManifestRegistry, RegistryEntry,
    ResolutionOutcome, ResolutionRefusal, UrlPinError, resolve_import,
    resolve_import_with_url_bytes,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

struct MapRegistry {
    manifests: HashMap<String, LibraryManifest>,
    deps: HashMap<String, Vec<String>>,
}

impl MapRegistry {
    fn new() -> Self {
        Self {
            manifests: HashMap::new(),
            deps: HashMap::new(),
        }
    }

    fn insert(&mut self, manifest: LibraryManifest, deps: Vec<String>) {
        let hash = manifest.hash.clone();
        self.manifests.insert(hash.clone(), manifest);
        self.deps.insert(hash, deps);
    }
}

impl ManifestRegistry for MapRegistry {
    fn entry(&self, manifest_hash: &str) -> Option<RegistryEntry<'_>> {
        let manifest = self.manifests.get(manifest_hash)?;
        let dependencies = self
            .deps
            .get(manifest_hash)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        Some(RegistryEntry {
            manifest,
            dependencies,
        })
    }
}

fn make_manifest(name: &str, hash: &str, reqs: &[&str]) -> LibraryManifest {
    LibraryManifest {
        name: name.to_owned(),
        version: "1.0.0".to_owned(),
        kind: LibraryKind::SourceLibrary,
        build_mode: BuildMode::CompileIn,
        hash: hash.to_owned(),
        license: "MIT".to_owned(),
        requirements: reqs
            .iter()
            .map(|r| PlatformRequirement {
                name: (*r).to_owned(),
                version_pin: None,
            })
            .collect(),
        subtypes: Vec::new(),
        attachments: Vec::new(),
        migrations: Vec::new(),
        source_url: None,
    }
}

proptest! {
    #[test]
    fn missing_manifest_and_cycle_refusals_propagate_through_gate(
        world in "[a-z][a-z0-9_-]{1,12}",
        lib_name in "[a-z][a-z0-9_-]{1,12}",
        hash_a in "[0-9a-f]{16}",
        hash_b in "[0-9a-f]{16}",
    ) {
        prop_assume!(hash_a != hash_b);

        // Empty registry -> ResolutionRefusal::UnknownManifest -> GateOutcome::ResolutionRefused.
        let empty = MapRegistry::new();
        let req = ImportRequest {
            importing_world: world.clone(),
            library_name: lib_name.clone(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: hash_a.clone(),
            source: ImportSource::Registry,
        };
        let rec = resolve_import(&empty, &req, None);
        prop_assert!(!rec.is_resolved());
        prop_assert!(matches!(rec.refusal(), Some(ResolutionRefusal::UnknownManifest { .. })), "expected UnknownManifest");

        let inputs = GateInputs {
            platform_surface: BTreeSet::new(),
            world_requested: BTreeSet::new(),
            discovered_used: BTreeSet::new(),
            discovered_used_certified: true,
            require_checked: true,
        };
        let verdict = check_import(&rec, &PROVIDER_REGISTRY, &inputs);
        prop_assert!(matches!(verdict.outcome, GateOutcome::ResolutionRefused(_)));
        prop_assert!(verdict.diagnostic.is_none());

        // Direct 2-node cycle A -> B -> A must be refused as a Cycle.
        let mut cyc = MapRegistry::new();
        cyc.insert(make_manifest(&lib_name, &hash_a, &[]), vec![hash_b.clone()]);
        cyc.insert(make_manifest("dep_b", &hash_b, &[]), vec![hash_a.clone()]);
        let cyc_rec = resolve_import(&cyc, &req, None);
        prop_assert!(!cyc_rec.is_resolved());
        prop_assert!(matches!(cyc_rec.refusal(), Some(ResolutionRefusal::Cycle { .. })), "expected Cycle");
    }

    #[test]
    fn resolved_pure_library_gate_fails_closed_when_used_set_uncertified(
        world in "[a-z][a-z0-9_-]{1,12}",
        lib_name in "[a-z][a-z0-9_-]{1,12}",
        hash in "[0-9a-f]{32}",
    ) {
        let mut reg = MapRegistry::new();
        reg.insert(make_manifest(&lib_name, &hash, &[]), Vec::new());
        let req = ImportRequest {
            importing_world: world,
            library_name: lib_name,
            library_version: "1.0.0".to_owned(),
            manifest_hash: hash,
            source: ImportSource::Registry,
        };
        let surface = CheckedSurface {
            platform: "roc-world".to_owned(),
            catalog_version: "1".to_owned(),
        };
        let rec = resolve_import(&reg, &req, Some(surface));
        prop_assert!(rec.is_resolved());
        prop_assert!(rec.is_pure());
        prop_assert_eq!(rec.closure_len(), 1);
        prop_assert!(matches!(rec.outcome, ResolutionOutcome::Resolved));

        // Certified empty used set -> Accepted.
        let ok_inputs = GateInputs {
            platform_surface: BTreeSet::new(),
            world_requested: BTreeSet::new(),
            discovered_used: BTreeSet::new(),
            discovered_used_certified: true,
            require_checked: true,
        };
        let ok_verdict = check_import(&rec, &PROVIDER_REGISTRY, &ok_inputs);
        prop_assert_eq!(ok_verdict.outcome, GateOutcome::Accepted);
        prop_assert!(ok_verdict.diagnostic.is_none());

        // Uncertified used set -> Refused with UncertifiedUsedSet.
        let uncert_inputs = GateInputs {
            discovered_used_certified: false,
            ..ok_inputs
        };
        let bad_verdict = check_import(&rec, &PROVIDER_REGISTRY, &uncert_inputs);
        prop_assert!(bad_verdict.diagnostic.is_some());
        if let GateOutcome::Refused(failures) = bad_verdict.outcome {
            prop_assert!(failures
                .iter()
                .any(|f| f.subreason == GateSubreason::UncertifiedUsedSet));
        } else {
            prop_assert!(false, "expected GateOutcome::Refused for uncertified used set");
        }
    }

    #[test]
    fn url_bytes_resolution_enforces_exact_blake3_pin_and_rejects_non_url(
        payload in prop::collection::vec(any::<u8>(), 1..64),
        flip in 1u8..=255u8,
    ) {
        let digest_hex = blake3::hash(&payload).to_hex().to_string();
        // The current pin contract spells a manifest hash as
        // `blake3:<64 lowercase hex>`; the resolver rejects any other
        // pin shape as UrlPinError::InvalidPin before comparing bytes.
        let pinned_hash = format!("blake3:{digest_hex}");
        let mut reg = MapRegistry::new();
        reg.insert(make_manifest("url_lib", &pinned_hash, &[]), Vec::new());

        // Non-URL import must return UrlPinError::NotUrlImport.
        let non_url_req = ImportRequest {
            importing_world: "demo".to_owned(),
            library_name: "url_lib".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: pinned_hash.clone(),
            source: ImportSource::Registry,
        };
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &non_url_req, None, &payload),
            Err(UrlPinError::NotUrlImport)
        );

        // URL import with matching bytes resolves cleanly.
        let url_req = ImportRequest {
            source: ImportSource::Url {
                url: "https://example.invalid/url_lib.tar".to_owned(),
            },
            ..non_url_req
        };
        let ok_rec = resolve_import_with_url_bytes(&reg, &url_req, None, &payload);
        prop_assert!(ok_rec.is_ok());
        if let Ok(rec) = ok_rec {
            prop_assert!(rec.is_resolved());
        }

        // Tampered bytes must return UrlPinError::DigestMismatch.
        let mut tampered = payload;
        tampered[0] ^= flip;
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &url_req, None, &tampered),
            Err(UrlPinError::DigestMismatch)
        );
    }
}
