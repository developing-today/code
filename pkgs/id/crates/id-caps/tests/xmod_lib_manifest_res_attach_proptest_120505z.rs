//! Cross-module property-based tests for `library_manifest`, `library_resolution`,
//! and `library_attach` (run `20261224-120505z`).
//!
//! Refs #4403, Refs #25105.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{
    AttachRefusal, AttachmentRegistry, EntityRecord, LibraryOffer, LibraryVersion,
};
use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest};
use id_caps::library_resolution::{
    ImportRequest, ImportSource, ManifestRegistry, RegistryEntry, ResolutionOutcome,
    ResolutionRefusal, UrlPinError, resolve_import, resolve_import_with_url_bytes,
};
use proptest::prelude::*;

struct MapRegistry {
    entries: BTreeMap<String, (LibraryManifest, Vec<String>)>,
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

fn render_manifest_kdl(name: &str, version: &str, hash: &str, reqs: &[&str]) -> String {
    let mut out = format!(
        "library \"{name}\" version=\"{version}\" {{\n    kind \"source-library\"\n    build-mode \"compile-in\"\n    hash \"{hash}\"\n    license \"MIT\"\n"
    );
    if !reqs.is_empty() {
        out.push_str("    platform {\n");
        for req in reqs {
            out.push_str(&format!("        requires \"{req}\"\n"));
        }
        out.push_str("    }\n");
    }
    out.push_str("}\n");
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `LibraryManifest::parse` parses valid catalog subsets cleanly, enforces
    /// `is_pure() == requirements.is_empty()`, and refuses unknown catalog names fail-closed.
    #[test]
    fn prop_library_manifest_parse_purity_and_unknown_rejection(
        use_roc in any::<bool>(),
        use_records in any::<bool>(),
        use_time in any::<bool>(),
        major in 0u64..10,
        minor in 0u64..20,
        patch in 0u64..20,
    ) {
        let mut reqs = Vec::new();
        if use_roc {
            reqs.push("RocCap");
        }
        if use_records {
            reqs.push("records.read");
        }
        if use_time {
            reqs.push("time.now");
        }
        let version = format!("{major}.{minor}.{patch}");
        let kdl = render_manifest_kdl("sample-lib", &version, "blake3:deadbeef", &reqs);
        let parsed = match LibraryManifest::parse(&kdl) {
            Ok(m) => m,
            Err(err) => return Err(TestCaseError::fail(format!("valid manifest failed: {err}"))),
        };
        prop_assert_eq!(parsed.kind, LibraryKind::SourceLibrary);
        prop_assert_eq!(parsed.build_mode, BuildMode::CompileIn);
        prop_assert_eq!(parsed.is_pure(), reqs.is_empty());
        prop_assert_eq!(parsed.requirement_names().len(), reqs.len());

        // Unknown catalog requirement must be rejected fail-closed.
        let bad_kdl = render_manifest_kdl(
            "bad-lib",
            &version,
            "blake3:bad000",
            &["nonexistent.capability.120505z"],
        );
        prop_assert!(LibraryManifest::parse(&bad_kdl).is_err());

        // LibraryOffer::from_manifest preserves parsed semver and requirement footprint.
        let offer = match LibraryOffer::from_manifest(&parsed) {
            Ok(o) => o,
            Err(err) => return Err(TestCaseError::fail(format!("offer build failed: {err}"))),
        };
        prop_assert_eq!(offer.version, LibraryVersion { major, minor, patch });
        prop_assert_eq!(offer.version.to_string(), version);
        prop_assert_eq!(offer.requirements.len(), reqs.len());
    }

    /// `resolve_import` unions transitive requirements across a dependency chain,
    /// detects cycles, and `resolve_import_with_url_bytes` enforces exact BLAKE3 pins.
    #[test]
    fn prop_library_resolution_closure_cycle_and_url_pin(
        payload in prop::collection::vec(any::<u8>(), 1..64),
        flip_idx in 0usize..64,
    ) {
        let pin = format!("blake3:{}", blake3::hash(&payload).to_hex());
        let dep_hash = "blake3:dep-120505z";

        let root_kdl = render_manifest_kdl("root-lib", "1.0.0", &pin, &["records.read"]);
        let dep_kdl = render_manifest_kdl("dep-lib", "1.0.0", dep_hash, &["time.now"]);
        let root_m = match LibraryManifest::parse(&root_kdl) {
            Ok(m) => m,
            Err(err) => return Err(TestCaseError::fail(format!("root parse failed: {err}"))),
        };
        let dep_m = match LibraryManifest::parse(&dep_kdl) {
            Ok(m) => m,
            Err(err) => return Err(TestCaseError::fail(format!("dep parse failed: {err}"))),
        };

        let mut reg = MapRegistry { entries: BTreeMap::new() };
        reg.entries.insert(pin.clone(), (root_m.clone(), vec![dep_hash.to_owned()]));
        reg.entries.insert(dep_hash.to_owned(), (dep_m.clone(), Vec::new()));

        let req = ImportRequest {
            importing_world: "world-x".to_owned(),
            library_name: "root-lib".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: pin.clone(),
            source: ImportSource::Url {
                url: "https://example.invalid/root-lib.tar".to_owned(),
            },
        };

        // Unverified URL import marks `declared_only == true` and unions both reqs.
        let unverified = resolve_import(&reg, &req, None);
        prop_assert_eq!(unverified.outcome, ResolutionOutcome::Resolved);
        prop_assert!(unverified.declared_only);
        let names: BTreeSet<&str> = unverified
            .transitive_requirements
            .iter()
            .map(|r| r.name.as_str())
            .collect();
        prop_assert_eq!(names, BTreeSet::from(["records.read", "time.now"]));

        // Verified URL bytes clear `declared_only`.
        let verified = match resolve_import_with_url_bytes(&reg, &req, None, &payload) {
            Ok(rec) => rec,
            Err(err) => return Err(TestCaseError::fail(format!("url pin failed: {err:?}"))),
        };
        prop_assert!(!verified.declared_only);
        prop_assert_eq!(verified.outcome, ResolutionOutcome::Resolved);

        // Flipping any byte produces DigestMismatch.
        let mut tampered = payload.clone();
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= 0x01;
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &req, None, &tampered),
            Err(UrlPinError::DigestMismatch)
        );

        // Introducing a cycle back to root refuses with ResolutionRefusal::Cycle.
        reg.entries.insert(dep_hash.to_owned(), (dep_m, vec![pin]));
        let cyclic = resolve_import(&reg, &req, None);
        prop_assert!(matches!(
            cyclic.outcome,
            ResolutionOutcome::Refused(ResolutionRefusal::Cycle { .. })
        ), "expected Refused");
    }

    /// `AttachmentRegistry` enforces intersection-only capability composition,
    /// defers staged changes until `begin_tick`, and refuses unauthorized actors.
    #[test]
    fn prop_library_attach_intersection_and_tick_boundary(
        entity_has_read in any::<bool>(),
        ceiling_has_read in any::<bool>(),
        major in 1u64..5,
    ) {
        let mut ceiling = BTreeSet::new();
        if ceiling_has_read {
            ceiling.insert("records.read".to_owned());
        }
        let mut held = BTreeSet::new();
        if entity_has_read {
            held.insert("records.read".to_owned());
        }

        let mut registry = AttachmentRegistry::new(ceiling, BTreeMap::new());
        registry.register_entity(EntityRecord {
            entity_id: "ent-1".to_owned(),
            class: "npc".to_owned(),
            owner: "alice".to_owned(),
            held_caps: held,
        });

        let version_str = format!("{major}.0.0");
        let kdl = render_manifest_kdl("reader-lib", &version_str, "blake3:reader1", &["records.read"]);
        let manifest = match LibraryManifest::parse(&kdl) {
            Ok(m) => m,
            Err(err) => return Err(TestCaseError::fail(format!("parse failed: {err}"))),
        };
        let offer = match LibraryOffer::from_manifest(&manifest) {
            Ok(o) => o,
            Err(err) => return Err(TestCaseError::fail(format!("offer failed: {err}"))),
        };

        // Non-owner without class attach capability is always refused.
        prop_assert_eq!(
            registry.attach("mallory", "ent-1", offer.clone()),
            Err(AttachRefusal::NotAuthorized {
                actor: "mallory".to_owned(),
            })
        );

        let res = registry.attach("alice", "ent-1", offer);
        if entity_has_read && ceiling_has_read {
            prop_assert!(res.is_ok());
            // Staged change is not yet active before begin_tick.
            prop_assert!(registry.attachment("ent-1", "blake3:reader1").is_none());
            let snap = registry.begin_tick();
            prop_assert!(snap.is_attached("ent-1", "blake3:reader1"));
            prop_assert!(registry.attachment("ent-1", "blake3:reader1").is_some());
        } else {
            prop_assert!(matches!(res, Err(AttachRefusal::CapabilityWidening { .. })), "expected Err");
            let snap = registry.begin_tick();
            prop_assert!(!snap.is_attached("ent-1", "blake3:reader1"));
        }
    }
}
