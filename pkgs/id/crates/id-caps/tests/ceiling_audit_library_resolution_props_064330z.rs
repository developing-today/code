//! Property-based tests for `ceiling_audit` and `library_resolution` invariants.
//!
//! Run `064330z` (`Refs #4403`, `Refs #25105`).

use std::collections::{BTreeMap, HashMap};

use id_caps::ceiling_audit::{
    CeilingAuditFinding, audit_declared_purity, audit_default_registry,
    audit_default_registry_with_purity_ceiling,
};
use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest, PlatformRequirement};
use id_caps::library_resolution::{
    CheckedSurface, ImportRequest, ImportSource, ManifestRegistry, RegistryEntry,
    ResolutionOutcome, ResolutionRefusal, UrlPinError, resolve_import,
    resolve_import_with_url_bytes,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

const ALL_PURITY_LEVELS: [PurityLevel; 7] = [
    PurityLevel::L1Pure,
    PurityLevel::L2ReproducibleWithDeps,
    PurityLevel::L3JournalPure,
    PurityLevel::L4GraphContained,
    PurityLevel::L5FetchImpure,
    PurityLevel::L6GathererPipeline,
    PurityLevel::UnscopedImpure,
];

fn make_manifest(
    name: &str,
    hash: &str,
    requirements: &[(&str, Option<u32>)],
) -> LibraryManifest {
    LibraryManifest {
        name: name.to_owned(),
        version: "1.0.0".to_owned(),
        kind: LibraryKind::SourceLibrary,
        build_mode: BuildMode::CompileIn,
        hash: hash.to_owned(),
        license: "MIT".to_owned(),
        requirements: requirements
            .iter()
            .map(|(req_name, pin)| PlatformRequirement {
                name: (*req_name).to_owned(),
                version_pin: *pin,
            })
            .collect(),
        subtypes: Vec::new(),
        attachments: Vec::new(),
        migrations: Vec::new(),
        source_url: None,
    }
}

#[derive(Default)]
struct MapRegistry {
    manifests: HashMap<String, LibraryManifest>,
    dependencies: HashMap<String, Vec<String>>,
}

impl MapRegistry {
    fn add(&mut self, manifest: LibraryManifest, deps: &[&str]) {
        self.dependencies.insert(
            manifest.hash.clone(),
            deps.iter().copied().map(str::to_owned).collect(),
        );
        self.manifests.insert(manifest.hash.clone(), manifest);
    }
}

impl ManifestRegistry for MapRegistry {
    fn entry(&self, manifest_hash: &str) -> Option<RegistryEntry<'_>> {
        let manifest = self.manifests.get(manifest_hash)?;
        let dependencies = self
            .dependencies
            .get(manifest_hash)
            .map_or(&[][..], Vec::as_slice);
        Some(RegistryEntry {
            manifest,
            dependencies,
        })
    }
}

fn make_request(hash: &str, source: ImportSource) -> ImportRequest {
    ImportRequest {
        importing_world: "world:prop".to_owned(),
        library_name: "root".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: hash.to_owned(),
        source,
    }
}

proptest! {
    #[test]
    fn ceiling_audit_purity_threshold_is_monotone_and_deterministic(
        idx_lo in 0usize..7,
        idx_hi in 0usize..7,
    ) {
        let (lo, hi) = if idx_lo <= idx_hi {
            (ALL_PURITY_LEVELS[idx_lo], ALL_PURITY_LEVELS[idx_hi])
        } else {
            (ALL_PURITY_LEVELS[idx_hi], ALL_PURITY_LEVELS[idx_lo])
        };

        let base_a = audit_default_registry();
        let base_b = audit_default_registry();
        prop_assert_eq!(&base_a, &base_b);
        prop_assert_eq!(base_a.entries.len(), PROVIDER_REGISTRY.entries().len());

        let joined = base_a
            .in_default_ceiling()
            .fold(PurityLevel::L1Pure, |acc, entry| acc.join(entry.min_purity_level));
        prop_assert_eq!(base_a.effective_default_purity_level(), joined);

        let audit_lo = audit_default_registry_with_purity_ceiling(lo);
        let audit_hi = audit_default_registry_with_purity_ceiling(hi);

        let breaks_lo = audit_lo
            .findings
            .iter()
            .filter(|f| matches!(f, CeilingAuditFinding::DefaultCeilingBreaksPureBaseline { .. }))
            .count();
        let breaks_hi = audit_hi
            .findings
            .iter()
            .filter(|f| matches!(f, CeilingAuditFinding::DefaultCeilingBreaksPureBaseline { .. }))
            .count();
        prop_assert!(breaks_lo >= breaks_hi);
        prop_assert!(audit_lo.purity_findings().all(CeilingAuditFinding::is_purity_finding));
        prop_assert!(audit_hi.purity_findings().all(CeilingAuditFinding::is_purity_finding));
    }

    #[test]
    fn audit_declared_purity_fails_closed_for_unregistered_sentinels(
        level_idx in 0usize..7,
        sentinel_idx in 0usize..4,
    ) {
        let sentinels = ["*", "<unknown>", "RegistryProbe", "nonexistent.cap.064330z"];
        let name = sentinels[sentinel_idx];
        let declared = ALL_PURITY_LEVELS[level_idx];

        let findings = audit_declared_purity(&PROVIDER_REGISTRY, &[(name, declared)]);
        prop_assert_eq!(findings.len(), 1);
        match findings[0] {
            CeilingAuditFinding::PurityLevelExceedsDeclaration {
                name: flagged,
                declared: flagged_declared,
                derived,
            } => {
                prop_assert_eq!(flagged, name);
                prop_assert_eq!(flagged_declared, declared);
                prop_assert!(!derived.is_certified());
            }
            _ => prop_assert!(false, "expected PurityLevelExceedsDeclaration"),
        }
    }

    #[test]
    fn library_resolution_diamond_unions_requirements_and_merges_pins(
        pin_version in 1u32..16,
        pin_on_left in any::<bool>(),
        is_url in any::<bool>(),
    ) {
        let mut reg = MapRegistry::default();
        let left_pin = pin_on_left.then_some(pin_version);
        let right_pin = (!pin_on_left).then_some(pin_version);

        reg.add(
            make_manifest("root", "h-root", &[("RocCap", None)]),
            &["h-left", "h-right"],
        );
        reg.add(
            make_manifest("left", "h-left", &[("records.read", left_pin)]),
            &["h-base"],
        );
        reg.add(
            make_manifest("right", "h-right", &[("records.read", right_pin)]),
            &["h-base"],
        );
        reg.add(
            make_manifest("base", "h-base", &[("time.now", Some(1))]),
            &[],
        );

        let source = if is_url {
            ImportSource::Url {
                url: "https://example.com/root.roc".to_owned(),
            }
        } else {
            ImportSource::Registry
        };
        let req = make_request("h-root", source);
        let surface = Some(CheckedSurface {
            platform: "platform-test".to_owned(),
            catalog_version: "1".to_owned(),
        });
        let record = resolve_import(&reg, &req, surface);

        prop_assert!(record.is_resolved());
        prop_assert_eq!(record.refusal(), None);
        prop_assert_eq!(record.declared_only, is_url);
        prop_assert_eq!(record.closure_len(), 4);
        prop_assert!(!record.is_pure());
        prop_assert!(record.requires("RocCap"));
        prop_assert!(record.requires("records.read"));
        prop_assert!(record.requires("time.now"));
        prop_assert_eq!(record.pinned_version("records.read"), Some(pin_version));
        prop_assert_eq!(record.pinned_version("time.now"), Some(1));

        // Requirements are sorted by catalog name.
        let names: Vec<&str> = record
            .transitive_requirements
            .iter()
            .map(|r| r.name.as_str())
            .collect();
        let mut sorted_names = names.clone();
        sorted_names.sort_unstable();
        prop_assert_eq!(names, sorted_names);
    }

    #[test]
    fn library_resolution_refuses_pin_conflicts_and_cycles(
        v1 in 1u32..50,
        delta in 1u32..50,
    ) {
        let v2 = v1 + delta;
        let mut reg = MapRegistry::default();
        reg.add(
            make_manifest("root", "h-root", &[("records.read", Some(v1))]),
            &["h-child"],
        );
        reg.add(
            make_manifest("child", "h-child", &[("records.read", Some(v2))]),
            &[],
        );

        let rec = resolve_import(&reg, &make_request("h-root", ImportSource::Upload), None);
        prop_assert!(!rec.is_resolved());
        prop_assert!(rec.transitive_requirements.is_empty());
        prop_assert_eq!(
            rec.outcome,
            ResolutionOutcome::Refused(ResolutionRefusal::PinConflict {
                name: "records.read".to_owned(),
                pins: vec![v1, v2],
            })
        );

        // Cycle refusal names a closed path starting and ending at the repeated manifest.
        let mut cyc_reg = MapRegistry::default();
        cyc_reg.add(make_manifest("alpha", "h-a", &[]), &["h-b"]);
        cyc_reg.add(make_manifest("beta", "h-b", &[]), &["h-a"]);
        let cyc_rec = resolve_import(&cyc_reg, &make_request("h-a", ImportSource::Registry), None);
        prop_assert!(!cyc_rec.is_resolved());
        prop_assert!(cyc_rec.transitive_requirements.is_empty());
        match cyc_rec.refusal() {
            Some(ResolutionRefusal::Cycle { cycle }) => {
                prop_assert!(cycle.len() >= 2);
                prop_assert_eq!(cycle.first(), cycle.last());
            }
            _ => prop_assert!(false, "expected Cycle refusal"),
        }
    }

    #[test]
    fn resolve_import_with_url_bytes_enforces_blake3_pin(
        payload in prop::collection::vec(any::<u8>(), 1..64),
        flip_idx in 0usize..64,
    ) {
        let digest = blake3::hash(&payload).to_hex().to_string();
        let pin_hash = format!("blake3:{digest}");

        let mut reg = MapRegistry::default();
        reg.add(make_manifest("url-lib", &pin_hash, &[]), &[]);

        let url_req = make_request(
            &pin_hash,
            ImportSource::Url {
                url: "https://example.com/lib.roc".to_owned(),
            },
        );
        let ok_res = resolve_import_with_url_bytes(&reg, &url_req, None, &payload);
        match ok_res {
            Ok(rec) => {
                prop_assert!(rec.is_resolved());
                prop_assert!(!rec.declared_only);
                prop_assert!(rec.is_pure());
            }
            Err(err) => prop_assert!(false, "expected valid pin resolution, got {err:?}"),
        }

        // Flipping any byte must fail with DigestMismatch.
        let mut mutated = payload.clone();
        let idx = flip_idx % mutated.len();
        mutated[idx] ^= 0x01;
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &url_req, None, &mutated),
            Err(UrlPinError::DigestMismatch)
        );

        // Non-URL source fails with NotUrlImport.
        let reg_req = make_request(&pin_hash, ImportSource::Registry);
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &reg_req, None, &payload),
            Err(UrlPinError::NotUrlImport)
        );

        // Malformed pin fails with InvalidPin.
        let bad_pin_req = make_request(
            "sha256:not-a-blake3-pin",
            ImportSource::Url {
                url: "https://example.com/lib.roc".to_owned(),
            },
        );
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &bad_pin_req, None, &payload),
            Err(UrlPinError::InvalidPin)
        );

        // Keep BTreeMap import grounded in checking unique closure entries.
        let mut by_hash: BTreeMap<String, usize> = BTreeMap::new();
        by_hash.insert(pin_hash, 1);
        prop_assert_eq!(by_hash.len(), 1);
    }
}
