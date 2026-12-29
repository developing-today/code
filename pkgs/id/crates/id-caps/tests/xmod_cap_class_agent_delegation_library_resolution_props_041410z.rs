//! Cross-module property-based tests for `cap_class`, `agent_delegation`,
//! and `library_resolution` (Run 139 / 041410z).
//!
//! Covers:
//! - Capability class table completeness, disclosing predicates, and
//!   fail-closed `UNKNOWN_CAP_CLASS` resolution.
//! - Ed25519 `RoleBinding` and `Delegation` issuance, scope attenuation,
//!   owner-only renewal, expiry, depth-1 enforcement, audit events, and
//!   hosted-edge `EdgeScopes` / `authorize_edge` invariants.
//! - Transitive library dependency resolution, DAG deduplication, pin
//!   merging, cycle/unknown/pin-conflict refusals, and BLAKE3 URL-byte pin
//!   verification.
//! - Cross-module composition of edge-authorized joins, verified URL library
//!   resolution, and capability-class disclosure mapping.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_caps::abuse_terms::AbuseTerms;
use id_caps::agent_delegation::{
    AgentId, DELEGATION_DEPTH, DEFAULT_LIFETIME_SECS, Delegation, DelegationRefusal, EdgeScopes,
    MAX_LIFETIME_SECS, MIN_LIFETIME_SECS, Role, RoleBinding, authorize_edge, verify_join,
    verify_join_audited,
};
use id_caps::cap_class::{
    CAP_CLASSES, CLASS_NONE, UNKNOWN_CAP_CLASS, cap_class, is_known_cap_class, resolve_cap_class,
};
use id_caps::library_manifest::{
    BuildMode, LibraryKind, LibraryManifest, PlatformRequirement,
};
use id_caps::library_resolution::{
    CheckedSurface, ImportRequest, ImportSource, ManifestRegistry, RegistryEntry,
    ResolutionOutcome, ResolutionRefusal, UrlPinError, resolve_import,
    resolve_import_with_url_bytes,
};
use id_caps::world_caps::{PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

struct MemRegistry {
    entries: BTreeMap<String, (LibraryManifest, Vec<String>)>,
}

impl MemRegistry {
    fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
        }
    }

    fn insert(&mut self, hash: String, manifest: LibraryManifest, deps: Vec<String>) {
        self.entries.insert(hash, (manifest, deps));
    }
}

impl ManifestRegistry for MemRegistry {
    fn entry(&self, manifest_hash: &str) -> Option<RegistryEntry<'_>> {
        self.entries
            .get(manifest_hash)
            .map(|(manifest, dependencies)| RegistryEntry {
                manifest,
                dependencies: dependencies.as_slice(),
            })
    }
}

fn synth_manifest(
    name: &str,
    hash: &str,
    requirements: Vec<PlatformRequirement>,
    url: Option<&str>,
) -> LibraryManifest {
    LibraryManifest {
        name: name.to_owned(),
        version: "1.0.0".to_owned(),
        kind: if url.is_some() {
            LibraryKind::UrlLibrary
        } else {
            LibraryKind::SourceLibrary
        },
        build_mode: BuildMode::CompileIn,
        hash: hash.to_owned(),
        license: "MIT".to_owned(),
        requirements,
        subtypes: Vec::new(),
        attachments: Vec::new(),
        migrations: Vec::new(),
        source_url: url.map(str::to_owned),
    }
}

fn arb_world_scopes() -> impl Strategy<Value = WorldScopes> {
    (0u8..128u8).prop_filter_map("valid WorldScopes bits", WorldScopes::from_bits)
}

proptest! {
    /// Suite 1: CapClass table completeness, disclosing invariants, and fail-closed lookups.
    #[test]
    fn cap_class_table_completeness_and_fail_closed_props(
        class_idx in 0usize..CAP_CLASSES.len(),
        entry_idx in 0usize..PRODUCTION_CATALOG_ENTRIES.len(),
        unknown_suffix in "[a-z0-9]{2,10}",
    ) {
        let cls = &CAP_CLASSES[class_idx];
        prop_assert_eq!(cap_class(cls.id), Some(cls));
        prop_assert_eq!(resolve_cap_class(cls.id), cls);
        prop_assert!(is_known_cap_class(cls.id));
        prop_assert_eq!(cls.disclosing(), cls.id != CLASS_NONE);
        prop_assert_eq!(cls.is_none(), cls.id == CLASS_NONE);

        // Unknown class IDs fail closed to UNKNOWN_CAP_CLASS.
        let fake_id = format!("unregistered.{unknown_suffix}");
        prop_assert_eq!(cap_class(&fake_id), None);
        prop_assert!(!is_known_cap_class(&fake_id));
        let resolved = resolve_cap_class(&fake_id);
        prop_assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
        prop_assert!(resolved.disclosing());
        prop_assert!(resolved.is_unknown());

        // Registered catalog entries resolve via ProviderRegistry; unknown names fail closed.
        let entry = &PRODUCTION_CATALOG_ENTRIES[entry_idx];
        let entry_cls = PROVIDER_REGISTRY.class_for_name(entry.name);
        prop_assert_eq!(entry_cls, entry.cap_class());
        prop_assert!(is_known_cap_class(entry_cls.id));

        let fake_provider = format!("missing.provider.{unknown_suffix}");
        prop_assert_eq!(PROVIDER_REGISTRY.class_for_name(&fake_provider), &UNKNOWN_CAP_CLASS);
    }

    /// Suite 2: Role lifetime bounds, RoleBinding signatures, and Delegation scope attenuation.
    #[test]
    fn agent_delegation_role_binding_and_attenuation_props(
        owner_seed in any::<[u8; 32]>(),
        agent_seed in any::<[u8; 32]>(),
        stranger_seed in any::<[u8; 32]>(),
        ceiling in arb_world_scopes(),
        requested in arb_world_scopes(),
        lifetime_secs in prop_oneof![
            0u64..MIN_LIFETIME_SECS,
            MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
            (MAX_LIFETIME_SECS + 1)..=(MAX_LIFETIME_SECS + 10_000),
        ],
        world in "[a-z][a-z0-9-]{2,10}",
        now in 1_000_000u64..2_000_000u64,
    ) {
        prop_assume!(owner_seed != stranger_seed);
        let owner_key = SigningKey::from_bytes(&owner_seed);
        let agent_key = SigningKey::from_bytes(&agent_seed);
        let stranger_key = SigningKey::from_bytes(&stranger_seed);
        let agent_id = AgentId::from_verifying_key(&agent_key.verifying_key());
        prop_assert_eq!(agent_id.to_hex().len(), 64);
        prop_assert!(agent_id.verifying_key().is_ok());

        let valid_life = (MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS).contains(&lifetime_secs);
        let role_res = Role::new("worker", ceiling, vec![world.clone()], lifetime_secs);
        prop_assert_eq!(role_res.is_ok(), valid_life);
        if !valid_life {
            prop_assert_eq!(role_res, Err(DelegationRefusal::LifetimeOutOfBounds));
            return Ok(());
        }

        if let Ok(role) = role_res {
            prop_assert!(role.applies_to(&world));
            prop_assert!(!role.applies_to("other-world-xyz"));

            // Binding to an unlisted world fails with RoleNotInWorld.
            prop_assert_eq!(
                RoleBinding::bind(&owner_key, "other-world-xyz", &role, agent_id),
                Err(DelegationRefusal::RoleNotInWorld)
            );

            let binding_res = RoleBinding::bind(&owner_key, &world, &role, agent_id);
            prop_assert!(binding_res.is_ok());
            if let Ok(binding) = binding_res {
                prop_assert!(binding.verify_signature().is_ok());

                // Tampered signature fails verification.
                let mut tampered = binding.clone();
                tampered.signature[0] ^= 0xFF;
                prop_assert_eq!(
                    tampered.verify_signature(),
                    Err(DelegationRefusal::BadBindingSignature)
                );

                // Non-owner issuance fails with NotOwner.
                prop_assert_eq!(
                    Delegation::issue(&stranger_key, &binding, WorldScopes::EMPTY, now, lifetime_secs),
                    Err(DelegationRefusal::NotOwner)
                );

                // Scope attenuation check: succeeds iff ceiling.implied().contains(requested).
                let within_ceiling = binding.ceiling.implied().contains(requested);
                let del_res = Delegation::issue(&owner_key, &binding, requested, now, lifetime_secs);
                prop_assert_eq!(del_res.is_ok(), within_ceiling);
                if !within_ceiling {
                    prop_assert_eq!(del_res, Err(DelegationRefusal::WidenedBeyondCeiling));
                }
            }
        }
    }

    /// Suite 3: verify_join expiry, depth-1 enforcement, owner-only renewal, and audit events.
    #[test]
    fn agent_delegation_verify_join_expiry_redelegation_and_audit_props(
        owner_seed in any::<[u8; 32]>(),
        agent_seed in any::<[u8; 32]>(),
        now in 1_000_000u64..2_000_000u64,
        elapsed in 0u64..=(DEFAULT_LIFETIME_SECS + 500),
    ) {
        prop_assume!(owner_seed != agent_seed);
        let owner_key = SigningKey::from_bytes(&owner_seed);
        let agent_key = SigningKey::from_bytes(&agent_seed);
        let agent_id = AgentId::from_verifying_key(&agent_key.verifying_key());

        if let Ok(role) = Role::new("helper", WorldScopes::ALL, vec!["w1".to_owned()], DEFAULT_LIFETIME_SECS)
            && let Ok(binding) = RoleBinding::bind(&owner_key, "w1", &role, agent_id)
            && let Ok(delegation) = Delegation::issue(&owner_key, &binding, WorldScopes::GUEST, now, DEFAULT_LIFETIME_SECS)
        {
            // Missing delegation -> NoDelegation + refused:no_delegation audit event.
            let (no_del_res, no_del_evt) = verify_join_audited(&binding, None, "w1", now);
            prop_assert_eq!(no_del_res, Err(DelegationRefusal::NoDelegation));
            prop_assert_eq!(no_del_evt.outcome.as_str(), "refused:no_delegation");
            prop_assert_eq!(no_del_evt.proof_ref, None);

            // Re-delegation (depth != 1) -> Redelegated.
            let mut deep = delegation.clone();
            deep.depth = DELEGATION_DEPTH + 1;
            prop_assert_eq!(
                verify_join(&binding, Some(&deep), "w1", now),
                Err(DelegationRefusal::Redelegated)
            );

            // Expiry boundary: valid iff check_time < expires_at.
            let check_time = now.saturating_add(elapsed);
            let (res, evt) = verify_join_audited(&binding, Some(&delegation), "w1", check_time);
            let proof_ref = delegation.proof_ref();
            prop_assert_eq!(evt.proof_ref.as_deref(), Some(proof_ref.as_str()));
            if check_time < delegation.expires_at {
                prop_assert!(res.is_ok());
                prop_assert_eq!(evt.outcome.as_str(), "granted");
                if let Ok(grant) = res {
                    prop_assert_eq!(grant.scopes, WorldScopes::GUEST);
                    prop_assert_eq!(grant.abuse_terms, AbuseTerms::default());
                    prop_assert_eq!(grant.expires_at, delegation.expires_at);
                }
            } else {
                prop_assert_eq!(res, Err(DelegationRefusal::Expired));
                prop_assert_eq!(evt.outcome.as_str(), "refused:expired");
            }

            // Renewal: agent cannot renew its own token; owner can.
            prop_assert_eq!(
                delegation.renew(&binding, &agent_key, check_time, DEFAULT_LIFETIME_SECS),
                Err(DelegationRefusal::NotOwner)
            );
            let renewed = delegation.renew(&binding, &owner_key, check_time, DEFAULT_LIFETIME_SECS);
            prop_assert!(renewed.is_ok());
            if let Ok(new_del) = renewed {
                prop_assert!(verify_join(&binding, Some(&new_del), "w1", check_time).is_ok());
            }
        }
    }

    /// Suite 4: EdgeScopes parsing and authorize_edge role-binding enforcement.
    #[test]
    fn agent_delegation_edge_scopes_and_authorize_edge_props(
        owner_seed in any::<[u8; 32]>(),
        agent_seed in any::<[u8; 32]>(),
        world in "[a-z][a-z0-9]{2,8}",
        role_name in "[a-z][a-z0-9]{2,8}",
        flip_order in any::<bool>(),
    ) {
        let scope_str = if flip_order {
            format!("role:{role_name} world:{world}")
        } else {
            format!("world:{world} role:{role_name}")
        };
        let parsed = EdgeScopes::parse(&scope_str);
        prop_assert_eq!(
            parsed.clone(),
            Ok(EdgeScopes {
                world: world.clone(),
                role: role_name.clone(),
            })
        );

        // Missing part or unknown token fails with BadEdgeScopes.
        prop_assert_eq!(
            EdgeScopes::parse(&format!("world:{world}")),
            Err(DelegationRefusal::BadEdgeScopes)
        );
        prop_assert_eq!(
            EdgeScopes::parse(&format!("world:{world} role:{role_name} extra:1")),
            Err(DelegationRefusal::BadEdgeScopes)
        );

        if let Ok(edge) = parsed {
            // No binding grants nothing.
            prop_assert_eq!(
                authorize_edge(&edge, None, None, 1_000),
                Err(DelegationRefusal::NoRoleBinding)
            );

            let owner_key = SigningKey::from_bytes(&owner_seed);
            let agent_key = SigningKey::from_bytes(&agent_seed);
            let agent_id = AgentId::from_verifying_key(&agent_key.verifying_key());
            if let Ok(role) = Role::new(&role_name, WorldScopes::GUEST, vec![world.clone()], DEFAULT_LIFETIME_SECS)
                && let Ok(binding) = RoleBinding::bind(&owner_key, &world, &role, agent_id)
                && let Ok(del) = Delegation::issue(&owner_key, &binding, WorldScopes::JOIN, 1_000, DEFAULT_LIFETIME_SECS)
            {
                let grant = authorize_edge(&edge, Some(&binding), Some(&del), 1_500);
                prop_assert!(grant.is_ok());

                // Mismatched edge world/role fails with BadEdgeScopes.
                let wrong_edge = EdgeScopes {
                    world: format!("{world}-other"),
                    role: role_name,
                };
                prop_assert_eq!(
                    authorize_edge(&wrong_edge, Some(&binding), Some(&del), 1_500),
                    Err(DelegationRefusal::BadEdgeScopes)
                );
            }
        }
    }

    /// Suite 5: Library resolution diamond DAG deduplication and transitive pin merging.
    #[test]
    fn library_resolution_dag_transitive_union_and_pin_merge_props(
        idx_a in 0usize..PRODUCTION_CATALOG_ENTRIES.len(),
        idx_b in 0usize..PRODUCTION_CATALOG_ENTRIES.len(),
        idx_c in 0usize..PRODUCTION_CATALOG_ENTRIES.len(),
        pin_c in any::<bool>(),
    ) {
        let ea = &PRODUCTION_CATALOG_ENTRIES[idx_a];
        let eb = &PRODUCTION_CATALOG_ENTRIES[idx_b];
        let ec = &PRODUCTION_CATALOG_ENTRIES[idx_c];

        // Diamond DAG: root -> [a, b], a -> [c], b -> [c].
        let mut reg = MemRegistry::new();
        reg.insert(
            "h_root".to_owned(),
            synth_manifest("root", "h_root", vec![], None),
            vec!["h_a".to_owned(), "h_b".to_owned()],
        );
        reg.insert(
            "h_a".to_owned(),
            synth_manifest(
                "lib_a",
                "h_a",
                vec![PlatformRequirement {
                    name: ea.name.to_owned(),
                    version_pin: Some(ea.version),
                }],
                None,
            ),
            vec!["h_c".to_owned()],
        );
        reg.insert(
            "h_b".to_owned(),
            synth_manifest(
                "lib_b",
                "h_b",
                vec![PlatformRequirement {
                    name: eb.name.to_owned(),
                    version_pin: None,
                }],
                None,
            ),
            vec!["h_c".to_owned()],
        );
        reg.insert(
            "h_c".to_owned(),
            synth_manifest(
                "lib_c",
                "h_c",
                vec![PlatformRequirement {
                    name: ec.name.to_owned(),
                    version_pin: if pin_c { Some(ec.version) } else { None },
                }],
                None,
            ),
            vec![],
        );

        let req = ImportRequest {
            importing_world: "world_1".to_owned(),
            library_name: "root".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: "h_root".to_owned(),
            source: ImportSource::Registry,
        };
        let surface = Some(CheckedSurface {
            platform: "id-host".to_owned(),
            catalog_version: "1".to_owned(),
        });
        let rec = resolve_import(&reg, &req, surface);
        prop_assert!(rec.is_resolved());
        prop_assert!(!rec.declared_only);
        prop_assert!(!rec.is_pure());
        // Diamond leaf h_c is visited exactly once -> closure_len == 4.
        prop_assert_eq!(rec.closure_len(), 4);

        let expected_names: BTreeSet<&str> = [ea.name, eb.name, ec.name].into_iter().collect();
        prop_assert_eq!(rec.transitive_requirements.len(), expected_names.len());
        // Sorted by catalog name.
        let names_vec: Vec<&str> = rec
            .transitive_requirements
            .iter()
            .map(|r| r.name.as_str())
            .collect();
        let expected_vec: Vec<&str> = expected_names.into_iter().collect();
        prop_assert_eq!(names_vec, expected_vec);
        prop_assert!(rec.requires(ea.name));
        prop_assert_eq!(rec.pinned_version(ea.name), Some(ea.version));
    }

    /// Suite 6: Library resolution cycle, unknown manifest, and pin-conflict refusals.
    #[test]
    fn library_resolution_cycle_unknown_and_pin_conflict_refusals_props(
        entry_idx in 0usize..PRODUCTION_CATALOG_ENTRIES.len(),
        pin_lo in 1u32..10u32,
        pin_delta in 1u32..10u32,
    ) {
        let entry = &PRODUCTION_CATALOG_ENTRIES[entry_idx];
        let pin_hi = pin_lo + pin_delta;

        // 1. Cycle: h1 -> h2 -> h1.
        let mut cyc_reg = MemRegistry::new();
        cyc_reg.insert("h1".to_owned(), synth_manifest("a", "h1", vec![], None), vec!["h2".to_owned()]);
        cyc_reg.insert("h2".to_owned(), synth_manifest("b", "h2", vec![], None), vec!["h1".to_owned()]);
        let cyc_req = ImportRequest {
            importing_world: "w".to_owned(),
            library_name: "a".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: "h1".to_owned(),
            source: ImportSource::Upload,
        };
        let cyc_rec = resolve_import(&cyc_reg, &cyc_req, None);
        prop_assert!(!cyc_rec.is_resolved());
        prop_assert!(cyc_rec.transitive_requirements.is_empty());
        if let Some(ResolutionRefusal::Cycle { cycle }) = cyc_rec.refusal() {
            prop_assert!(cycle.len() >= 3);
            prop_assert_eq!(cycle.first(), cycle.last());
        } else {
            prop_assert!(false, "expected Cycle refusal");
        }

        // 2. Unknown manifest hash.
        let unk_req = ImportRequest {
            importing_world: "w".to_owned(),
            library_name: "missing".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: "h_missing".to_owned(),
            source: ImportSource::Registry,
        };
        let unk_rec = resolve_import(&cyc_reg, &unk_req, None);
        prop_assert_eq!(
            unk_rec.refusal(),
            Some(&ResolutionRefusal::UnknownManifest {
                hash: "h_missing".to_owned(),
            })
        );

        // 3. Pin conflict: root -> [d1 (pin_lo), d2 (pin_hi)] on same capability.
        let mut pin_reg = MemRegistry::new();
        pin_reg.insert(
            "hr".to_owned(),
            synth_manifest("r", "hr", vec![], None),
            vec!["hd1".to_owned(), "hd2".to_owned()],
        );
        pin_reg.insert(
            "hd1".to_owned(),
            synth_manifest(
                "d1",
                "hd1",
                vec![PlatformRequirement {
                    name: entry.name.to_owned(),
                    version_pin: Some(pin_lo),
                }],
                None,
            ),
            vec![],
        );
        pin_reg.insert(
            "hd2".to_owned(),
            synth_manifest(
                "d2",
                "hd2",
                vec![PlatformRequirement {
                    name: entry.name.to_owned(),
                    version_pin: Some(pin_hi),
                }],
                None,
            ),
            vec![],
        );
        let pin_req = ImportRequest {
            importing_world: "w".to_owned(),
            library_name: "r".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: "hr".to_owned(),
            source: ImportSource::Registry,
        };
        let pin_rec = resolve_import(&pin_reg, &pin_req, None);
        prop_assert_eq!(
            pin_rec.refusal(),
            Some(&ResolutionRefusal::PinConflict {
                name: entry.name.to_owned(),
                pins: vec![pin_lo, pin_hi],
            })
        );
    }

    /// Suite 7: URL import BLAKE3 pin verification and declared_only flag transitions.
    #[test]
    fn library_resolution_url_pin_bytes_verification_props(
        bytes in prop::collection::vec(any::<u8>(), 1..128),
        flip_idx in 0usize..128usize,
    ) {
        let hex = blake3::hash(&bytes).to_hex().as_str().to_owned();
        let pin = format!("blake3:{hex}");
        let url = "https://cdn.example.org/lib.wasm";

        let mut reg = MemRegistry::new();
        reg.insert(pin.clone(), synth_manifest("ulib", &pin, vec![], Some(url)), vec![]);

        let url_req = ImportRequest {
            importing_world: "w".to_owned(),
            library_name: "ulib".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: pin.clone(),
            source: ImportSource::Url { url: url.to_owned() },
        };

        // Unverified resolve_import marks URL imports declared_only = true.
        let unverified = resolve_import(&reg, &url_req, None);
        prop_assert!(unverified.is_resolved());
        prop_assert!(unverified.declared_only);

        // Verified bytes clear declared_only to false.
        let verified = resolve_import_with_url_bytes(&reg, &url_req, None, &bytes);
        prop_assert!(verified.is_ok());
        if let Ok(rec) = verified {
            prop_assert!(rec.is_resolved());
            prop_assert!(!rec.declared_only);
            prop_assert!(rec.is_pure());
        }

        // Flipping any byte causes DigestMismatch.
        let mut tampered = bytes.clone();
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= 0x01;
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &url_req, None, &tampered),
            Err(UrlPinError::DigestMismatch)
        );

        // Non-URL import returns NotUrlImport.
        let reg_req = ImportRequest {
            source: ImportSource::Registry,
            ..url_req.clone()
        };
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &reg_req, None, &bytes),
            Err(UrlPinError::NotUrlImport)
        );

        // Malformed pin (uppercase or missing prefix) returns InvalidPin.
        let bad_pin_req = ImportRequest {
            manifest_hash: format!("blake3:{}", hex.to_ascii_uppercase()),
            ..url_req
        };
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &bad_pin_req, None, &bytes),
            Err(UrlPinError::InvalidPin)
        );
    }

    /// Suite 8: Cross-module edge join + verified URL library resolution + CapClass disclosure.
    #[test]
    fn xmod_delegation_resolution_cap_class_disclosure_props(
        owner_seed in any::<[u8; 32]>(),
        agent_seed in any::<[u8; 32]>(),
        entry_idx in 0usize..PRODUCTION_CATALOG_ENTRIES.len(),
        artifact in prop::collection::vec(any::<u8>(), 4..64),
    ) {
        let entry = &PRODUCTION_CATALOG_ENTRIES[entry_idx];
        let owner_key = SigningKey::from_bytes(&owner_seed);
        let agent_key = SigningKey::from_bytes(&agent_seed);
        let agent_id = AgentId::from_verifying_key(&agent_key.verifying_key());

        // 1. Authorize agent join at hosted edge.
        let edge_res = EdgeScopes::parse("world:alpha role:builder");
        prop_assert!(edge_res.is_ok());
        if let Ok(edge) = edge_res
            && let Ok(role) = Role::new("builder", WorldScopes::ALL, vec!["alpha".to_owned()], DEFAULT_LIFETIME_SECS)
            && let Ok(binding) = RoleBinding::bind(&owner_key, "alpha", &role, agent_id)
            && let Ok(del) = Delegation::issue(&owner_key, &binding, WorldScopes::GUEST, 10_000, DEFAULT_LIFETIME_SECS)
        {
            let grant = authorize_edge(&edge, Some(&binding), Some(&del), 10_100);
            prop_assert!(grant.is_ok());
            if let Ok(grant) = grant {
                // 2. Verify a URL library artifact and resolve its transitive requirements for the joined world.
                let pin = format!("blake3:{}", blake3::hash(&artifact).to_hex());
                let url = "https://cdn.example.org/mod.wasm";
                let mut reg = MemRegistry::new();
                reg.insert(
                    pin.clone(),
                    synth_manifest(
                        "mod_alpha",
                        &pin,
                        vec![PlatformRequirement {
                            name: entry.name.to_owned(),
                            version_pin: Some(entry.version),
                        }],
                        Some(url),
                    ),
                    vec![],
                );
                let import_req = ImportRequest {
                    importing_world: grant.world,
                    library_name: "mod_alpha".to_owned(),
                    library_version: "1.0.0".to_owned(),
                    manifest_hash: pin,
                    source: ImportSource::Url { url: url.to_owned() },
                };
                let resolved = resolve_import_with_url_bytes(&reg, &import_req, None, &artifact);
                prop_assert!(resolved.is_ok());
                if let Ok(rec) = resolved {
                    prop_assert_eq!(rec.outcome, ResolutionOutcome::Resolved);
                    // 3. Every resolved transitive requirement maps to a known CapClass.
                    for req in &rec.transitive_requirements {
                        let cls = PROVIDER_REGISTRY.class_for_name(&req.name);
                        prop_assert!(is_known_cap_class(cls.id));
                        prop_assert_eq!(resolve_cap_class(cls.id), cls);
                    }
                }
            }
        }
    }
}
