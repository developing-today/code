#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_caps::declaration::{
    CURRENT_FORMAT_VERSION, ContractVersion, DeclarationRefusal, DeclarationRegistry,
    LifecycleState, ProviderIdentity, SignedManifest, host_attested_identity, project_static,
};
use id_caps::library_gate::{
    GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest, PlatformRequirement};
use id_caps::library_resolution::{
    CheckedSurface, ImportRequest, ImportSource, ManifestRegistry, RegistryEntry,
    ResolutionOutcome, ResolutionRefusal, UrlPinError, resolve_import,
    resolve_import_with_url_bytes,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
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

fn make_manifest(name: &str, hash: &str, reqs: Vec<PlatformRequirement>) -> LibraryManifest {
    LibraryManifest {
        name: name.to_owned(),
        version: "1.0.0".to_owned(),
        kind: LibraryKind::SourceLibrary,
        build_mode: BuildMode::CompileIn,
        hash: hash.to_owned(),
        license: "MIT".to_owned(),
        requirements: reqs,
        subtypes: Vec::new(),
        attachments: Vec::new(),
        migrations: Vec::new(),
        source_url: None,
    }
}

proptest! {
    #[test]
    fn library_resolution_url_pin_cycle_pin_conflict_and_gate_uncertified(
        payload in prop::collection::vec(any::<u8>(), 1..64),
        pin_a in 1_u32..5,
        pin_b in 6_u32..10,
    ) {
        let valid_hash = format!("blake3:{}", blake3::hash(&payload).to_hex());

        let mut entries = BTreeMap::new();
        entries.insert(
            valid_hash.clone(),
            (make_manifest("url-lib", &valid_hash, Vec::new()), Vec::new()),
        );
        let reg = MapRegistry { entries };

        // Non-URL import rejected by resolve_import_with_url_bytes.
        let reg_req = ImportRequest {
            importing_world: "w-1".to_owned(),
            library_name: "url-lib".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: valid_hash.clone(),
            source: ImportSource::Registry,
        };
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &reg_req, None, &payload),
            Err(UrlPinError::NotUrlImport)
        );

        // Malformed pin rejected with InvalidPin.
        let bad_pin_req = ImportRequest {
            manifest_hash: "sha256:not-blake3".to_owned(),
            source: ImportSource::Url {
                url: "https://example.invalid/lib.tar".to_owned(),
            },
            ..reg_req.clone()
        };
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &bad_pin_req, None, &payload),
            Err(UrlPinError::InvalidPin)
        );

        // Mutated payload rejected with DigestMismatch.
        let url_req = ImportRequest {
            source: ImportSource::Url {
                url: "https://example.invalid/lib.tar".to_owned(),
            },
            ..reg_req
        };
        let mut tampered = payload.clone();
        tampered[0] ^= 0xFF;
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &url_req, None, &tampered),
            Err(UrlPinError::DigestMismatch)
        );

        // Matching payload resolves with declared_only == false.
        let surface = Some(CheckedSurface {
            platform: "id-platform".to_owned(),
            catalog_version: "1".to_owned(),
        });
        let verified_rec =
            resolve_import_with_url_bytes(&reg, &url_req, surface, &payload).unwrap();
        prop_assert_eq!(&verified_rec.outcome, &ResolutionOutcome::Resolved);
        prop_assert!(!verified_rec.declared_only);

        // Uncertified discovered_used must always be refused by check_import.
        let uncert_inputs = GateInputs {
            platform_surface: BTreeSet::new(),
            world_requested: BTreeSet::new(),
            discovered_used: BTreeSet::new(),
            discovered_used_certified: false,
            require_checked: true,
        };
        let verdict = check_import(&verified_rec, &PROVIDER_REGISTRY, &uncert_inputs);
        match verdict.outcome {
            GateOutcome::Refused(ref failures) => {
                prop_assert!(failures.iter().any(|f| f.subreason == GateSubreason::UncertifiedUsedSet));
                let diag = verdict.diagnostic.as_ref().unwrap();
                prop_assert_eq!(diag.code, IMPORT_REQUIREMENT_UNMET);
            }
            other => prop_assert!(false, "expected Refused, got {other:?}"),
        }

        // Cycle refusal propagates unchanged through check_import.
        let mut cyc_entries = BTreeMap::new();
        cyc_entries.insert(
            "h-a".to_owned(),
            (make_manifest("a", "h-a", Vec::new()), vec!["h-b".to_owned()]),
        );
        cyc_entries.insert(
            "h-b".to_owned(),
            (make_manifest("b", "h-b", Vec::new()), vec!["h-a".to_owned()]),
        );
        let cyc_reg = MapRegistry { entries: cyc_entries };
        let cyc_req = ImportRequest {
            importing_world: "w-1".to_owned(),
            library_name: "a".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: "h-a".to_owned(),
            source: ImportSource::Registry,
        };
        let cyc_rec = resolve_import(&cyc_reg, &cyc_req, None);
        prop_assert!(matches!(cyc_rec.outcome, ResolutionOutcome::Refused(ResolutionRefusal::Cycle { .. })), "expected ResolutionOutcome");
        let cyc_verdict = check_import(&cyc_rec, &PROVIDER_REGISTRY, &uncert_inputs);
        prop_assert!(matches!(cyc_verdict.outcome, GateOutcome::ResolutionRefused(ResolutionRefusal::Cycle { .. })), "expected GateOutcome");
        prop_assert!(cyc_verdict.diagnostic.is_none());

        // Pin conflict between two manifests in closure is refused with ascending pins.
        let mut pin_entries = BTreeMap::new();
        pin_entries.insert(
            "h-root".to_owned(),
            (
                make_manifest(
                    "root",
                    "h-root",
                    vec![PlatformRequirement {
                        name: "clock.now".to_owned(),
                        version_pin: Some(pin_a),
                    }],
                ),
                vec!["h-dep".to_owned()],
            ),
        );
        pin_entries.insert(
            "h-dep".to_owned(),
            (
                make_manifest(
                    "dep",
                    "h-dep",
                    vec![PlatformRequirement {
                        name: "clock.now".to_owned(),
                        version_pin: Some(pin_b),
                    }],
                ),
                Vec::new(),
            ),
        );
        let pin_reg = MapRegistry { entries: pin_entries };
        let pin_req = ImportRequest {
            manifest_hash: "h-root".to_owned(),
            ..cyc_req
        };
        let pin_rec = resolve_import(&pin_reg, &pin_req, None);
        prop_assert_eq!(
            pin_rec.outcome,
            ResolutionOutcome::Refused(ResolutionRefusal::PinConflict {
                name: "clock.now".to_owned(),
                pins: vec![pin_a, pin_b],
            })
        );
    }

    #[test]
    fn declaration_contract_version_signature_tamper_and_rollback_refusal(
        maj_a in 0_u32..5,
        min_a in 0_u32..20,
        maj_b in 0_u32..5,
        min_b in 0_u32..20,
        key_seed_a in 1_u8..120,
        key_seed_b in 121_u8..250,
        epoch in 1_u64..10,
        version in 2_u64..20,
    ) {
        let va = ContractVersion { major: maj_a, minor: min_a };
        let vb = ContractVersion { major: maj_b, minor: min_b };
        prop_assert!(va.compatible_with(&va));
        prop_assert_eq!(va.compatible_with(&vb), vb.compatible_with(&va));
        prop_assert_eq!(va.compatible_with(&vb), maj_a == maj_b);

        let id1 = host_attested_identity("provider.deterministic");
        let id2 = host_attested_identity("provider.deterministic");
        prop_assert_eq!(id1, id2);
        prop_assert_eq!(id1.to_hex().len(), 64);

        let key_a = SigningKey::from_bytes(&[key_seed_a; 32]);
        let key_b = SigningKey::from_bytes(&[key_seed_b; 32]);
        let base_entry = PROVIDER_REGISTRY.entries().first().unwrap();

        let mut decl = project_static(base_entry);
        decl.format_version = CURRENT_FORMAT_VERSION;
        decl.provider = ProviderIdentity::from_verifying_key(&key_a.verifying_key());
        decl.name = format!("prop.provider.{key_seed_a}");
        decl.epoch = epoch;
        decl.manifest_version = version;
        decl.issued_at = 1_000;
        decl.expires_at = None;

        let signed = SignedManifest::sign(decl.clone(), &key_a);
        prop_assert!(signed.verify_signature().is_ok());

        // Tampering any signed field invalidates the signature.
        let mut tampered = signed.clone();
        tampered.declaration.manifest_version = version + 1;
        prop_assert_eq!(tampered.verify_signature(), Err(DeclarationRefusal::BadSignature));

        let mut registry = DeclarationRegistry::new();
        let digest = registry.file_signed(&signed, 1_000).unwrap();
        let rec = registry.fetch_by_digest(&digest).unwrap();
        prop_assert_eq!(rec.state, LifecycleState::Filed);

        // Same epoch with <= version is refused as RollbackVersion.
        let mut rollback_v = decl.clone();
        rollback_v.manifest_version = version - 1;
        let signed_rb_v = SignedManifest::sign(rollback_v, &key_a);
        prop_assert_eq!(
            registry.file_signed(&signed_rb_v, 1_001),
            Err(DeclarationRefusal::RollbackVersion)
        );

        // Lower epoch is refused as RollbackEpoch.
        let mut rollback_e = decl.clone();
        rollback_e.epoch = epoch - 1;
        rollback_e.manifest_version = version + 5;
        let signed_rb_e = SignedManifest::sign(rollback_e, &key_a);
        prop_assert_eq!(
            registry.file_signed(&signed_rb_e, 1_002),
            Err(DeclarationRefusal::RollbackEpoch)
        );

        // Same name under a different key is refused as NameCollision.
        let mut collision = decl;
        collision.provider = ProviderIdentity::from_verifying_key(&key_b.verifying_key());
        collision.manifest_version = version + 1;
        let signed_coll = SignedManifest::sign(collision, &key_b);
        prop_assert_eq!(
            registry.file_signed(&signed_coll, 1_003),
            Err(DeclarationRefusal::NameCollision)
        );
    }
}
