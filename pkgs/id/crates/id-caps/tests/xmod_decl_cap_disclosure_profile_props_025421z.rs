//! Cross-module property-based tests covering `declaration`, `cap_disclosure`,
//! and `cap_profile` invariants in `id-caps`.
//!
//! Producer batch Run 116 (`025421z`), `Refs #20785`, `Refs #4403`.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_caps::cap_disclosure::{
    BoundCapabilityScan, CapabilityDisclosure, DisclosureError, ReleaseAuditTarget,
    ReleaseCapabilityDisclosure, ReleaseDisclosureError,
};
use id_caps::cap_expr::{CapExpr, CapRequirementsDoc, OptionalClause};
use id_caps::cap_profile::{CapName, CapProfileError, TypedCapProfile};
use id_caps::declaration::{
    ContractVersion, DeclarationRefusal, DeclarationRegistry, ProviderIdentity, SignedManifest,
    host_attested_identity, project_static,
};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

const KNOWN_SAMPLE_CAPS: [&str; 5] = [
    "time.now",
    "chat.say",
    "world.info",
    "players.list",
    "records.read",
];

fn subset_from_mask(mask: u8) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    for (idx, name) in KNOWN_SAMPLE_CAPS.iter().enumerate() {
        if (mask & (1u8 << idx)) != 0 {
            set.insert((*name).to_owned());
        }
    }
    set
}

fn expr_from_mask(mask: u8, mode: u8) -> CapExpr {
    let atoms: Vec<CapExpr> = KNOWN_SAMPLE_CAPS
        .iter()
        .enumerate()
        .filter(|(idx, _)| (mask & (1u8 << idx)) != 0)
        .map(|(_, name)| CapExpr::Atom {
            cap: (*name).to_owned(),
            params: BTreeMap::new(),
        })
        .collect();
    if atoms.is_empty() {
        return CapExpr::Atom {
            cap: KNOWN_SAMPLE_CAPS[0].to_owned(),
            params: BTreeMap::new(),
        };
    }
    match mode % 3 {
        0 => CapExpr::AllOf(atoms),
        1 => CapExpr::AnyOf(atoms),
        _ => CapExpr::Prefer(atoms),
    }
}

proptest! {
    #[test]
    fn prop_declaration_provider_identity_and_contract_version(
        seed in any::<[u8; 32]>(),
        name_a in "[a-z0-9._-]{1,20}",
        name_b in "[a-z0-9._-]{1,20}",
        maj_a in any::<u32>(),
        min_a in any::<u32>(),
        maj_b in any::<u32>(),
        min_b in any::<u32>(),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let id = ProviderIdentity::from_verifying_key(&sk.verifying_key());
        prop_assert!(id.verifying_key().is_ok());

        let hex = id.to_hex();
        prop_assert_eq!(hex.len(), 64);
        prop_assert!(hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        // host_attested_identity is deterministic and separates distinct names.
        let ha1 = host_attested_identity(&name_a);
        let ha2 = host_attested_identity(&name_a);
        let hb = host_attested_identity(&name_b);
        prop_assert_eq!(ha1, ha2);
        if name_a != name_b {
            prop_assert_ne!(ha1, hb);
        }

        // ContractVersion compatibility is reflexive, symmetric, and depends strictly on major.
        let va = ContractVersion { major: maj_a, minor: min_a };
        let vb = ContractVersion { major: maj_b, minor: min_b };
        prop_assert!(va.compatible_with(&va));
        prop_assert_eq!(va.compatible_with(&vb), vb.compatible_with(&va));
        prop_assert_eq!(va.compatible_with(&vb), maj_a == maj_b);
    }

    #[test]
    fn prop_declaration_signed_manifest_verify_and_tamper(
        seed in any::<[u8; 32]>(),
        entry_idx in 0usize..100usize,
        epoch in any::<u64>(),
        manifest_version in 1u64..10_000u64,
        issued_at in any::<u64>(),
        tamper_idx in 0usize..64usize,
    ) {
        let entries = PROVIDER_REGISTRY.entries();
        prop_assume!(!entries.is_empty());
        let entry = &entries[entry_idx % entries.len()];

        let sk = SigningKey::from_bytes(&seed);
        let identity = ProviderIdentity::from_verifying_key(&sk.verifying_key());
        let mut decl = project_static(entry);
        decl.provider = identity;
        decl.epoch = epoch;
        decl.manifest_version = manifest_version;
        decl.issued_at = issued_at;

        // Canonical bytes are deterministic and domain-separated ("id.provider-manifest.v1").
        let canon = decl.canonical_bytes();
        prop_assert_eq!(canon.clone(), decl.canonical_bytes());
        let domain = b"id.provider-manifest.v1";
        let mut expected_prefix = u32::try_from(domain.len())
            .map_err(|e| TestCaseError::fail(e.to_string()))?
            .to_be_bytes()
            .to_vec();
        expected_prefix.extend_from_slice(domain);
        prop_assert!(canon.starts_with(&expected_prefix));

        let digest = decl.digest();
        prop_assert_eq!(digest.len(), 64);
        prop_assert!(digest.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        // Sign and verify; single-bit signature tamper must fail closed.
        let signed = SignedManifest::sign(decl, &sk);
        prop_assert_eq!(signed.verify_signature(), Ok(()));

        let mut tampered = signed;
        if let Some(slot) = tampered.signature.get_mut(tamper_idx) {
            *slot ^= 0x01;
        }
        let err = tampered.verify_signature();
        prop_assert_eq!(err, Err(DeclarationRefusal::BadSignature));
        if let Err(ref refusal) = err {
            prop_assert_eq!(refusal.code(), "declaration.bad_signature");
        }
    }

    #[test]
    fn prop_declaration_registry_static_catalog_and_resolve(
        probe_idx in 0usize..100usize,
    ) {
        let mut reg = DeclarationRegistry::new();
        let digests = reg.load_static_catalog(&PROVIDER_REGISTRY);
        prop_assert_eq!(digests.len(), PROVIDER_REGISTRY.entries().len());
        prop_assert_eq!(reg.declaration_view().len(), digests.len());

        if !digests.is_empty() {
            let pick = &digests[probe_idx % digests.len()];
            prop_assert!(reg.fetch_by_digest(pick).is_some());
        }
        let ceilings_a = reg.default_ceiling_names();
        let ceilings_b = reg.default_ceiling_names();
        prop_assert_eq!(ceilings_a, ceilings_b);
    }

    #[test]
    fn prop_cap_disclosure_unknown_requested_and_missing_scan(
        req_mask in 0u8..32u8,
        unknown_suffix in "[a-z0-9]{1,12}",
    ) {
        let req = subset_from_mask(req_mask);
        let disclosure = CapabilityDisclosure::from_scan(req.clone(), None)
            .map_err(|e| TestCaseError::fail(format!("unexpected error: {e:?}")))?;
        prop_assert!(disclosure.is_unknown());
        prop_assert!(!disclosure.is_certified());
        prop_assert_eq!(disclosure.state_name(), "unknown");
        prop_assert_eq!(disclosure.requested_caps(), &req);
        prop_assert!(disclosure.certified_used().is_none());
        prop_assert!(disclosure.requested_not_observed().is_none());

        // Any unknown requested capability fails closed with UnknownRequested.
        let mut bad_req = req;
        let fake = format!("nonexistent.cap.{unknown_suffix}");
        bad_req.insert(fake.clone());
        let err = CapabilityDisclosure::from_scan(bad_req, None);
        match err {
            Err(DisclosureError::UnknownRequested(set)) => {
                prop_assert!(set.contains(&fake));
                prop_assert_eq!(DisclosureError::UnknownRequested(set).code(), "unknown_requested");
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected UnknownRequested, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn prop_cap_disclosure_uncertified_scan_never_claims_certified(
        req_mask in 0u8..32u8,
        used_mask in 0u8..32u8,
        partial in any::<bool>(),
    ) {
        let req = subset_from_mask(req_mask);
        let used = subset_from_mask(used_mask);
        let scan = UsedCaps::new(used, false, ["main.init".to_owned()].into_iter().collect(), partial, BTreeSet::new())
            .map_err(|e| TestCaseError::fail(format!("UsedCaps::new failed: {e:?}")))?;

        let disclosure = CapabilityDisclosure::from_scan(req, Some(&scan))
            .map_err(|e| TestCaseError::fail(format!("from_scan failed: {e:?}")))?;
        prop_assert!(!disclosure.is_certified());
        prop_assert!(!disclosure.is_unknown());
        prop_assert_eq!(disclosure.state_name(), "not_certified");
        prop_assert!(disclosure.certified_used().is_none());
        prop_assert!(disclosure.requested_not_observed().is_none());

        let json_val = serde_json::to_value(&disclosure)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let discovered = json_val
            .get("discovered_used")
            .ok_or_else(|| TestCaseError::fail("missing discovered_used"))?;
        prop_assert_eq!(
            discovered.get("state").and_then(serde_json::Value::as_str),
            Some("not_certified")
        );
        let expected_reason = if partial {
            "partial_scope"
        } else {
            "uncertified_analysis"
        };
        prop_assert_eq!(
            discovered.get("reason").and_then(serde_json::Value::as_str),
            Some(expected_reason)
        );
        prop_assert_eq!(
            discovered
                .get("partial")
                .and_then(|p| p.get("non_authoritative"))
                .and_then(serde_json::Value::as_bool),
            Some(true)
        );
    }

    #[test]
    fn prop_release_capability_disclosure_target_binding_and_digests(
        release in any::<[u8; 32]>(),
        program in any::<[u8; 32]>(),
        analyzer in any::<[u8; 32]>(),
        flip_byte in 0usize..32usize,
        req_mask in 0u8..32u8,
    ) {
        let target = ReleaseAuditTarget { release, program };
        let req = subset_from_mask(req_mask);

        // Missing scan succeeds with unknown disclosure and no analyzer digest.
        let no_scan = ReleaseCapabilityDisclosure::from_bound_scan(target, req.clone(), None)
            .map_err(|e| TestCaseError::fail(format!("no_scan failed: {e:?}")))?;
        prop_assert_eq!(no_scan.format_name(), "id.release-capability-audit.v1");
        prop_assert_eq!(no_scan.release_blake3().len(), 64);
        prop_assert_eq!(no_scan.program_blake3().len(), 64);
        prop_assert!(no_scan.analyzer_blake3().is_none());
        prop_assert!(no_scan.disclosure().is_unknown());

        // Matching bound scan records 64-hex analyzer digest.
        let used = UsedCaps::new(BTreeSet::new(), false, ["main.init".to_owned()].into_iter().collect(), false, BTreeSet::new())
            .map_err(|e| TestCaseError::fail(format!("UsedCaps::new failed: {e:?}")))?;
        let bound_ok = BoundCapabilityScan {
            target,
            analyzer,
            used: &used,
        };
        let with_scan =
            ReleaseCapabilityDisclosure::from_bound_scan(target, req.clone(), Some(bound_ok))
                .map_err(|e| TestCaseError::fail(format!("with_scan failed: {e:?}")))?;
        let analyzer_hex = with_scan
            .analyzer_blake3()
            .ok_or_else(|| TestCaseError::fail("expected analyzer_blake3"))?;
        prop_assert_eq!(analyzer_hex.len(), 64);

        // Mismatched program digest fails closed with TargetMismatch.
        let mut wrong_program = program;
        wrong_program[flip_byte] ^= 0x01;
        let mismatched = BoundCapabilityScan {
            target: ReleaseAuditTarget {
                release,
                program: wrong_program,
            },
            analyzer,
            used: &used,
        };
        let err = ReleaseCapabilityDisclosure::from_bound_scan(target, req, Some(mismatched));
        prop_assert_eq!(err.clone(), Err(ReleaseDisclosureError::TargetMismatch));
        if let Err(ref e) = err {
            prop_assert_eq!(e.code(), "target_mismatch");
        }
    }

    #[test]
    fn prop_cap_name_parse_and_ordering_invariants(
        idx_a in 0usize..100usize,
        idx_b in 0usize..100usize,
        bad_suffix in "[a-z0-9]{1,10}",
    ) {
        let valid_entries: Vec<&str> = PROVIDER_REGISTRY
            .entries()
            .iter()
            .map(|e| e.name)
            .filter(|name| *name != "RegistryProbe")
            .collect();
        prop_assume!(!valid_entries.is_empty());

        let name_a = valid_entries[idx_a % valid_entries.len()];
        let name_b = valid_entries[idx_b % valid_entries.len()];
        let cap_a = CapName::parse(name_a)
            .map_err(|e| TestCaseError::fail(format!("CapName::parse({name_a}) failed: {e}")))?;
        let cap_b = CapName::parse(name_b)
            .map_err(|e| TestCaseError::fail(format!("CapName::parse({name_b}) failed: {e}")))?;

        prop_assert_eq!(cap_a.as_str(), name_a);
        prop_assert_eq!(cap_a.to_string(), name_a);
        prop_assert_eq!(cap_a.cmp(&cap_b), name_a.cmp(name_b));
        prop_assert_eq!(cap_a == cap_b, name_a == name_b);

        // RegistryProbe, wildcard, unknown marker, and bogus names fail closed.
        prop_assert_eq!(
            CapName::parse("RegistryProbe"),
            Err(CapProfileError::TestOnlyCapability)
        );
        prop_assert!(matches!(
            CapName::parse("*"),
            Err(CapProfileError::UnknownCapability { .. })
        ), "expected UnknownCapability");
        prop_assert!(matches!(
            CapName::parse("<unknown>"),
            Err(CapProfileError::UnknownCapability { .. })
        ), "expected UnknownCapability");
        let bogus = format!("bogus.cap.{bad_suffix}");
        prop_assert_eq!(
            CapName::parse(&bogus),
            Err(CapProfileError::UnknownCapability { name: bogus })
        );
    }

    #[test]
    fn prop_typed_cap_profile_doc_roundtrip_and_name_sets(
        req_mask in 1u8..32u8,
        opt_mask in 0u8..32u8,
        req_mode in 0u8..3u8,
        opt_mode in 0u8..3u8,
        include_opt in any::<bool>(),
    ) {
        let optional = if include_opt && opt_mask != 0 {
            vec![OptionalClause {
                id: "opt-feature".to_owned(),
                expr: expr_from_mask(opt_mask, opt_mode),
                degrade_note: Some("Graceful fallback".to_owned()),
            }]
        } else {
            Vec::new()
        };

        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: expr_from_mask(req_mask, req_mode),
            optional,
        };

        let profile = TypedCapProfile::from_doc(&doc)
            .map_err(|e| TestCaseError::fail(format!("from_doc failed: {e}")))?;
        prop_assert_eq!(profile.to_doc(), doc);
        prop_assert_eq!(profile.has_optional(), !profile.optional.is_empty());

        let expected_union: BTreeSet<CapName> = profile
            .required_names()
            .union(&profile.optional_names())
            .copied()
            .collect();
        prop_assert_eq!(profile.names(), expected_union);
        for cap in profile.names() {
            prop_assert!(profile.contains(cap));
        }
    }

    #[test]
    fn prop_typed_cap_profile_subset_and_diff_invariants(
        req_a in 1u8..32u8,
        opt_a in 0u8..32u8,
        req_b in 1u8..32u8,
        opt_b in 0u8..32u8,
    ) {
        let make_profile = |rm: u8, om: u8| -> Result<TypedCapProfile, CapProfileError> {
            let optional = if om != 0 {
                vec![OptionalClause {
                    id: "opt-a".to_owned(),
                    expr: expr_from_mask(om, 0),
                    degrade_note: None,
                }]
            } else {
                Vec::new()
            };
            TypedCapProfile::from_doc(&CapRequirementsDoc {
                schema_version: 1,
                required: expr_from_mask(rm, 0),
                optional,
            })
        };

        let pa = make_profile(req_a, opt_a)
            .map_err(|e| TestCaseError::fail(format!("make_profile a failed: {e}")))?;
        let pb = make_profile(req_b, opt_b)
            .map_err(|e| TestCaseError::fail(format!("make_profile b failed: {e}")))?;

        // Reflexivity.
        prop_assert!(pa.is_subset_of(&pa));
        prop_assert!(pa.names_not_in(&pa).is_empty());
        prop_assert!(pa.required_names_not_in(&pa).is_empty());

        // Subset iff diff is empty.
        let diff = pa.names_not_in(&pb);
        prop_assert_eq!(pa.is_subset_of(&pb), diff.is_empty());

        // Required diff is always a subset of full diff.
        let req_diff = pa.required_names_not_in(&pb);
        prop_assert!(req_diff.is_subset(&diff));
    }

    #[test]
    fn prop_typed_cap_profile_rejects_unknown_and_probe(
        bad_suffix in "[a-z0-9]{1,12}",
    ) {
        let probe_doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::Atom {
                cap: "RegistryProbe".to_owned(),
                params: BTreeMap::new(),
            },
            optional: Vec::new(),
        };
        prop_assert_eq!(
            TypedCapProfile::from_doc(&probe_doc),
            Err(CapProfileError::TestOnlyCapability)
        );

        let fake_name = format!("bogus.profile.{bad_suffix}");
        let bad_opt_doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::Atom {
                cap: KNOWN_SAMPLE_CAPS[0].to_owned(),
                params: BTreeMap::new(),
            },
            optional: vec![OptionalClause {
                id: "bad-opt".to_owned(),
                expr: CapExpr::Atom {
                    cap: fake_name.clone(),
                    params: BTreeMap::new(),
                },
                degrade_note: None,
            }],
        };
        prop_assert_eq!(
            TypedCapProfile::from_doc(&bad_opt_doc),
            Err(CapProfileError::UnknownCapability { name: fake_name })
        );
    }
}
