//! Cross-module property-based invariant tests for
//! `platform_performance_fixture`, `library_resolution`, and `ceiling_audit`.
//!
//! Run 100 (`104815z`) additive test suite covering deterministic ECS workload
//! fixture invariants, transitive library dependency resolution and BLAKE3 URL
//! pin verification, and D7 / Track G ceiling-composition audits.

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use ed25519_dalek::SigningKey;
use id_caps::ceiling_audit::{
    CeilingAuditFinding, audit_declared_purity, audit_default_registry,
    audit_default_registry_with_purity_ceiling,
};
use id_caps::declaration::ProviderIdentity;
use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest, PlatformRequirement};
use id_caps::library_resolution::{
    ImportRequest, ImportSource, ManifestRegistry, RegistryEntry, ResolutionOutcome,
    ResolutionRefusal, UrlPinError, resolve_import, resolve_import_with_url_bytes,
};
use id_caps::platform_declaration::{SignedPlatformDeclaration, gemini_platform_declaration};
use id_caps::platform_performance_fixture::{
    EcsWorkloadFixture, GuestRuntimeProfile, HostProfile, PerformanceFixtureError,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

fn make_manifest(name: &str, hash: &str, reqs: &[(&str, Option<u32>)]) -> LibraryManifest {
    LibraryManifest {
        name: name.to_owned(),
        version: "1.0.0".to_owned(),
        kind: LibraryKind::SourceLibrary,
        build_mode: BuildMode::CompileIn,
        hash: hash.to_owned(),
        license: "MIT".to_owned(),
        requirements: reqs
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
struct InMemoryRegistry {
    manifests: HashMap<String, LibraryManifest>,
    deps: HashMap<String, Vec<String>>,
}

impl InMemoryRegistry {
    fn insert(&mut self, manifest: LibraryManifest, dependencies: Vec<String>) {
        self.deps.insert(manifest.hash.clone(), dependencies);
        self.manifests.insert(manifest.hash.clone(), manifest);
    }
}

impl ManifestRegistry for InMemoryRegistry {
    fn entry(&self, manifest_hash: &str) -> Option<RegistryEntry<'_>> {
        let manifest = self.manifests.get(manifest_hash)?;
        let dependencies = self.deps.get(manifest_hash).map_or(&[][..], Vec::as_slice);
        Some(RegistryEntry {
            manifest,
            dependencies,
        })
    }
}

fn make_signed_declaration(seed: [u8; 32]) -> (SigningKey, SignedPlatformDeclaration) {
    let key = SigningKey::from_bytes(&seed);
    let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
    let decl = SignedPlatformDeclaration::sign(
        gemini_platform_declaration(identity, 1, 1_700_000_000),
        &key,
    );
    (key, decl)
}

proptest! {
    #[test]
    fn prop_perf_fixture_zero_and_overflow_bounds(
        nonzero in 1u64..1000u64,
        e in 1u64..=64u64,
        u in 1u64..=32u64,
        alt_e in 1u64..=64u64,
        alt_u in 1u64..=32u64,
    ) {
        prop_assert_eq!(
            EcsWorkloadFixture::new(0, nonzero),
            Err(PerformanceFixtureError::ZeroWork)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(nonzero, 0),
            Err(PerformanceFixtureError::ZeroWork)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(u64::MAX, 1),
            Err(PerformanceFixtureError::WorkCountOverflow)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(1, u64::MAX),
            Err(PerformanceFixtureError::WorkCountOverflow)
        );

        let Ok(fixture) = EcsWorkloadFixture::new(e, u) else {
            return Err(TestCaseError::fail("small valid fixture counts must succeed"));
        };
        prop_assert_eq!(fixture.entity_count(), e);
        prop_assert_eq!(fixture.updates_per_batch(), u);
        prop_assert_eq!(fixture.update_operations_per_batch(), e * u);

        let digest = fixture.digest();
        prop_assert_eq!(digest.len(), 64);
        prop_assert!(digest.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        prop_assert_eq!(&digest, &fixture.digest());

        if (alt_e, alt_u) != (e, u) {
            let Ok(other) = EcsWorkloadFixture::new(alt_e, alt_u) else {
                return Err(TestCaseError::fail("alt fixture must succeed"));
            };
            prop_assert_ne!(digest, other.digest());
        }
    }

    #[test]
    fn prop_perf_fixture_run_batch_matches_closed_form_oracle(
        e in 1u64..=64u64,
        u in 1u64..=32u64,
    ) {
        let Ok(fixture) = EcsWorkloadFixture::new(e, u) else {
            return Err(TestCaseError::fail("valid fixture must construct"));
        };
        let mut expected = 0_u64;
        for id in 0..e {
            let vel = (id % 17) + 1;
            let final_pos = id.wrapping_add(u.wrapping_mul(vel));
            expected = expected.wrapping_add(final_pos);
        }
        let Ok(first) = fixture.run_batch() else {
            return Err(TestCaseError::fail("run_batch must succeed"));
        };
        let Ok(second) = fixture.run_batch() else {
            return Err(TestCaseError::fail("second run_batch must succeed"));
        };
        prop_assert_eq!(first, expected);
        prop_assert_eq!(second, expected);
    }

    #[test]
    fn prop_perf_fixture_measure_validation_rejects_bad_inputs(
        seed in any::<[u8; 32]>(),
        sub_ms_micros in 0u64..1000u64,
        zero_cores in any::<bool>(),
    ) {
        let (key, decl) = make_signed_declaration(seed);
        let Ok(fixture) = EcsWorkloadFixture::new(4, 2) else {
            return Err(TestCaseError::fail("fixture(4, 2) must construct"));
        };
        let guest = GuestRuntimeProfile {
            guest: "guest-app".to_owned(),
            guest_version: "1.0.0".to_owned(),
            runtime: "roc-wasm".to_owned(),
            runtime_version: "1.0.0".to_owned(),
        };
        let good_host = HostProfile {
            name: "host-a".to_owned(),
            cpu_model: "x86_64".to_owned(),
            cpu_cores: 4,
            memory_bytes: 1024 * 1024,
            os_release: "linux-6.1".to_owned(),
        };

        prop_assert_eq!(
            fixture.measure_signed_evidence(
                &decl,
                &key,
                &guest,
                &good_host,
                0,
                Duration::from_millis(1),
            ),
            Err(PerformanceFixtureError::ZeroSamples)
        );
        prop_assert_eq!(
            fixture.measure_signed_evidence(
                &decl,
                &key,
                &guest,
                &good_host,
                1,
                Duration::from_micros(sub_ms_micros),
            ),
            Err(PerformanceFixtureError::WindowTooShort)
        );

        let mut bad_host = good_host;
        if zero_cores {
            bad_host.cpu_cores = 0;
        } else {
            bad_host.memory_bytes = 0;
        }
        prop_assert_eq!(
            fixture.measure_signed_evidence(
                &decl,
                &key,
                &guest,
                &bad_host,
                1,
                Duration::from_millis(1),
            ),
            Err(PerformanceFixtureError::InvalidHostProfile)
        );
    }

    #[test]
    fn prop_library_resolution_dag_diamond_union_and_pin_merge(
        pin_shared in prop::option::of(1u32..50u32),
        pin_left in prop::option::of(1u32..50u32),
        use_upload in any::<bool>(),
    ) {
        let mut reg = InMemoryRegistry::default();
        reg.insert(
            make_manifest("root", "h-root", &[("cap.root", None), ("cap.shared", None)]),
            vec!["h-left".to_owned(), "h-right".to_owned()],
        );
        reg.insert(
            make_manifest("left", "h-left", &[("cap.left", pin_left)]),
            vec!["h-shared".to_owned()],
        );
        reg.insert(
            make_manifest("right", "h-right", &[("cap.right", None)]),
            vec!["h-shared".to_owned()],
        );
        reg.insert(
            make_manifest("shared", "h-shared", &[("cap.shared", pin_shared)]),
            vec![],
        );

        let req = ImportRequest {
            importing_world: "world:test".to_owned(),
            library_name: "root".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: "h-root".to_owned(),
            source: if use_upload {
                ImportSource::Upload
            } else {
                ImportSource::Registry
            },
        };
        let rec = resolve_import(&reg, &req, None);
        prop_assert!(rec.is_resolved());
        prop_assert!(!rec.declared_only);
        prop_assert_eq!(rec.closure_len(), 4);
        prop_assert!(!rec.is_pure());

        let expected: BTreeMap<&str, Option<u32>> = BTreeMap::from([
            ("cap.left", pin_left),
            ("cap.right", None),
            ("cap.root", None),
            ("cap.shared", pin_shared),
        ]);
        prop_assert_eq!(rec.transitive_requirements.len(), expected.len());
        for ((name, pin), actual) in expected.iter().zip(rec.transitive_requirements.iter()) {
            prop_assert_eq!(actual.name.as_str(), *name);
            prop_assert_eq!(actual.version_pin, *pin);
            prop_assert!(rec.requires(name));
            prop_assert_eq!(rec.pinned_version(name), *pin);
        }
    }

    #[test]
    fn prop_library_resolution_pin_conflict_always_refused(
        cap in "[a-z][a-z0-9.]{1,12}",
        v1 in 1u32..100u32,
        delta in 1u32..100u32,
    ) {
        let v2 = v1 + delta;
        let mut reg = InMemoryRegistry::default();
        reg.insert(
            make_manifest("root", "h-root", &[(&cap, Some(v2))]),
            vec!["h-dep".to_owned()],
        );
        reg.insert(
            make_manifest("dep", "h-dep", &[(&cap, Some(v1))]),
            vec![],
        );

        let req = ImportRequest {
            importing_world: "world:test".to_owned(),
            library_name: "root".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: "h-root".to_owned(),
            source: ImportSource::Registry,
        };
        let rec = resolve_import(&reg, &req, None);
        prop_assert!(!rec.is_resolved());
        prop_assert!(!rec.is_pure());
        prop_assert!(rec.transitive_requirements.is_empty());
        prop_assert_eq!(
            rec.outcome,
            ResolutionOutcome::Refused(ResolutionRefusal::PinConflict {
                name: cap,
                pins: vec![v1, v2],
            })
        );
    }

    #[test]
    fn prop_library_resolution_cycle_refusal_names_closed_loop(
        cycle_len in 1usize..=6usize,
    ) {
        let mut reg = InMemoryRegistry::default();
        for idx in 0..cycle_len {
            let next = (idx + 1) % cycle_len;
            let name = format!("lib{idx}");
            let hash = format!("h-{idx}");
            let dep_hash = format!("h-{next}");
            reg.insert(make_manifest(&name, &hash, &[]), vec![dep_hash]);
        }

        let req = ImportRequest {
            importing_world: "world:test".to_owned(),
            library_name: "lib0".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: "h-0".to_owned(),
            source: ImportSource::Registry,
        };
        let rec = resolve_import(&reg, &req, None);
        prop_assert!(!rec.is_resolved());
        prop_assert!(rec.transitive_requirements.is_empty());
        match rec.refusal() {
            Some(ResolutionRefusal::Cycle { cycle }) => {
                prop_assert_eq!(cycle.len(), cycle_len + 1);
                prop_assert_eq!(cycle.first(), cycle.last());
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Cycle refusal, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn prop_library_resolution_unknown_manifest_refused(
        missing in "[a-z0-9-]{4,16}",
        as_dep in any::<bool>(),
    ) {
        let mut reg = InMemoryRegistry::default();
        let root_hash = if as_dep {
            let root = format!("root-{missing}");
            reg.insert(make_manifest("root", &root, &[]), vec![missing.clone()]);
            root
        } else {
            missing.clone()
        };

        let req = ImportRequest {
            importing_world: "world:test".to_owned(),
            library_name: "root".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: root_hash,
            source: ImportSource::Registry,
        };
        let rec = resolve_import(&reg, &req, None);
        prop_assert!(!rec.is_resolved());
        prop_assert!(rec.transitive_requirements.is_empty());
        prop_assert_eq!(
            rec.refusal(),
            Some(&ResolutionRefusal::UnknownManifest { hash: missing })
        );
    }

    #[test]
    fn prop_library_resolution_url_bytes_blake3_pin_verification(
        payload in prop::collection::vec(any::<u8>(), 1..128),
        flip_idx in 0usize..128usize,
    ) {
        let digest_hex = blake3::hash(&payload).to_hex();
        let pin = format!("blake3:{digest_hex}");

        let mut reg = InMemoryRegistry::default();
        reg.insert(make_manifest("url-lib", &pin, &[]), vec![]);

        let url_req = ImportRequest {
            importing_world: "world:test".to_owned(),
            library_name: "url-lib".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: pin.clone(),
            source: ImportSource::Url {
                url: "https://example.invalid/lib.tar".to_owned(),
            },
        };
        let declared_rec = resolve_import(&reg, &url_req, None);
        prop_assert!(declared_rec.is_resolved());
        prop_assert!(declared_rec.declared_only);

        let non_url_req = ImportRequest {
            source: ImportSource::Registry,
            ..url_req.clone()
        };
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &non_url_req, None, &payload),
            Err(UrlPinError::NotUrlImport)
        );

        let bad_pin_req = ImportRequest {
            manifest_hash: "not-a-blake3-pin".to_owned(),
            ..url_req.clone()
        };
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &bad_pin_req, None, &payload),
            Err(UrlPinError::InvalidPin)
        );

        let mut tampered = payload.clone();
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= 0xFF;
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &url_req, None, &tampered),
            Err(UrlPinError::DigestMismatch)
        );

        let Ok(verified_rec) = resolve_import_with_url_bytes(&reg, &url_req, None, &payload) else {
            return Err(TestCaseError::fail("matching BLAKE3 payload must resolve"));
        };
        prop_assert!(verified_rec.is_resolved());
        prop_assert!(!verified_rec.declared_only);
        prop_assert!(verified_rec.is_pure());
    }

    #[test]
    fn prop_ceiling_audit_default_registry_determinism_and_purity_monotonicity(
        use_pure_threshold in any::<bool>(),
    ) {
        let first = audit_default_registry();
        let second = audit_default_registry();
        prop_assert_eq!(&first, &second);
        prop_assert_eq!(first.entries.len(), PROVIDER_REGISTRY.entries().len());

        let eff = first.effective_default_purity_level();
        for entry in first.in_default_ceiling() {
            prop_assert!(eff >= entry.min_purity_level);
            prop_assert!(
                first
                    .findings_for(entry.name)
                    .any(|f| matches!(f, CeilingAuditFinding::IncludedAtEntry { .. })),
                "expected IncludedAtEntry finding"
            );
        }

        let threshold = if use_pure_threshold {
            PurityLevel::L1Pure
        } else {
            PurityLevel::UnscopedImpure
        };
        let with_purity = audit_default_registry_with_purity_ceiling(threshold);
        prop_assert_eq!(&with_purity.entries, &first.entries);
        prop_assert!(with_purity.findings.len() >= first.findings.len());
        for finding in with_purity.purity_findings() {
            prop_assert!(finding.is_purity_finding());
        }
    }

    #[test]
    fn prop_ceiling_audit_declared_purity_fails_closed_on_unknown_and_under_declarations(
        sentinel_idx in 0usize..4usize,
        declare_impure in any::<bool>(),
    ) {
        const SENTINELS: [&str; 4] = ["*", "<unknown>", "RegistryProbe", "nonexistent.provider"];
        let sentinel = SENTINELS[sentinel_idx];
        let declared = if declare_impure {
            PurityLevel::UnscopedImpure
        } else {
            PurityLevel::L1Pure
        };

        let findings = audit_declared_purity(&PROVIDER_REGISTRY, &[(sentinel, declared)]);
        prop_assert_eq!(findings.len(), 1);
        prop_assert!(findings[0].is_purity_finding());
        prop_assert_eq!(findings[0].provider_name(), sentinel);
        prop_assert!(
            matches!(
                findings[0],
                CeilingAuditFinding::PurityLevelExceedsDeclaration {
                    name,
                    declared: d,
                    ..
                } if name == sentinel && d == declared
            ),
            "expected PurityLevelExceedsDeclaration"
        );

        let base_audit = audit_default_registry();
        prop_assert_eq!(base_audit.findings_for(sentinel).count(), 0);
    }
}
