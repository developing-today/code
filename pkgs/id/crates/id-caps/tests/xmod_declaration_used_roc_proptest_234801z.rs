//! Cross-module property-based tests for `declaration`, `used_caps`, and `roc_cap_req`.
//!
//! Run telemetry: `Gemini` (runtime exposes only the generic name `Gemini`)
//! | `2026-12-23T23:48:01Z` (`2026-12-23T17:48:01-06:00`).
//!
//! Covers:
//! - `DeclarationRegistry::load_static_catalog` alignment with `world_caps::default_ceiling_names()`
//!   and `project_static` canonical byte / digest determinism plus `SignedManifest` verification.
//! - `ContractVersion::compatible_with` equivalence-relation laws (reflexive, symmetric, transitive)
//!   and `ProviderIdentity::to_hex` canonical 64-char lowercase hex formatting.
//! - `UsedCaps::new` analyzer-sealing (#25003), `to_record_string` / `parse_record` round-trip,
//!   `pair_with_declared` set-difference invariants, and `partition_by_purity` disjointness /
//!   uncertified fail-closed `UnscopedImpure` enforcement.
//! - `roc_cap_req` (`generate_cap_req`, `generate_cap_result`, `compose_capability_declarations`)
//!   consistency across `PurityLevel` values.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::cap_expr::{CAP_EXPR_SCHEMA_VERSION, CapExpr, CapRequirementsDoc};
use id_caps::declaration::{
    ContractVersion, DeclarationRegistry, ProviderIdentity, SignedManifest, project_static,
};
use id_caps::roc_cap_req::{
    compose_capability_declarations, generate_cap_req, generate_cap_result,
};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel, default_ceiling_names};
use proptest::prelude::*;

fn arb_purity_level() -> impl Strategy<Value = PurityLevel> {
    prop_oneof![
        Just(PurityLevel::L1Pure),
        Just(PurityLevel::L2ReproducibleWithDeps),
        Just(PurityLevel::L3JournalPure),
        Just(PurityLevel::L4GraphContained),
        Just(PurityLevel::L5FetchImpure),
        Just(PurityLevel::L6GathererPipeline),
        Just(PurityLevel::UnscopedImpure),
    ]
}

fn arb_catalog_subset() -> impl Strategy<Value = BTreeSet<String>> {
    let names = PROVIDER_REGISTRY.ordered_names();
    let len = names.len();
    prop::collection::btree_set(0usize..len, 0..=8).prop_map(move |idxs| {
        idxs.into_iter()
            .filter_map(|i| names.get(i).map(|s| (*s).to_owned()))
            .collect()
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `ContractVersion::compatible_with` is an equivalence relation on `major`,
    /// and `ProviderIdentity::to_hex` always yields 64 lowercase hex characters.
    #[test]
    fn contract_version_equivalence_and_identity_hex_format(
        maj_a in 0u32..8u32,
        min_a in 0u32..32u32,
        maj_b in 0u32..8u32,
        min_b in 0u32..32u32,
        maj_c in 0u32..8u32,
        min_c in 0u32..32u32,
        key_bytes in prop::array::uniform32(any::<u8>()),
    ) {
        let a = ContractVersion { major: maj_a, minor: min_a };
        let b = ContractVersion { major: maj_b, minor: min_b };
        let c = ContractVersion { major: maj_c, minor: min_c };

        prop_assert!(a.compatible_with(&a));
        prop_assert_eq!(a.compatible_with(&b), b.compatible_with(&a));
        prop_assert_eq!(a.compatible_with(&b), a.major == b.major);
        if a.compatible_with(&b) && b.compatible_with(&c) {
            prop_assert!(a.compatible_with(&c));
        }

        let id = ProviderIdentity(key_bytes);
        let hex = id.to_hex();
        prop_assert_eq!(hex.len(), 64);
        prop_assert!(hex.bytes().all(|ch| ch.is_ascii_hexdigit() && !ch.is_ascii_uppercase()));
    }

    /// `UsedCaps::new` refuses `certified = true` (#25003), round-trips cleanly
    /// via `to_record_string` / `parse_record`, pairs accurately with declared sets,
    /// and partitions into disjoint pure/impure subsets failing closed to `UnscopedImpure`.
    #[test]
    fn used_caps_roundtrip_pairing_and_purity_partition(
        used in arb_catalog_subset(),
        declared in arb_catalog_subset(),
        partial in any::<bool>(),
    ) {
        let entry_points = BTreeSet::from(["main.roc".to_owned()]);

        // Analyzer sealing: public `UsedCaps::new` must refuse `certified = true`.
        let sealed = UsedCaps::new(
            used.clone(),
            true,
            entry_points.clone(),
            partial,
            BTreeSet::new(),
        );
        prop_assert!(sealed.is_err());

        let Ok(record) = UsedCaps::new(
            used.clone(),
            false,
            entry_points,
            partial,
            BTreeSet::new(),
        ) else {
            prop_assert!(false, "uncertified UsedCaps::new with valid catalog names must succeed");
            return Ok(());
        };

        prop_assert!(!record.certified());
        prop_assert_eq!(record.partial(), partial);
        prop_assert_eq!(record.used(), &used);

        let serialized = record.to_record_string("world:test-subject");
        let Ok((parsed_subject, parsed_record)) = UsedCaps::parse_record(&serialized) else {
            prop_assert!(false, "UsedCaps::parse_record must parse output of to_record_string");
            return Ok(());
        };
        prop_assert_eq!(parsed_subject, "world:test-subject");
        prop_assert_eq!(parsed_record, record.clone());

        let pairing = record.pair_with_declared(&declared);
        let expected_under: BTreeSet<String> = used.difference(&declared).cloned().collect();
        prop_assert_eq!(pairing.under_declared, expected_under);
        prop_assert!(pairing.over_declared.is_none());
        prop_assert!(!pairing.unknown_use);
        prop_assert_eq!(pairing.partial, partial);

        let partition = record.partition_by_purity();
        prop_assert!(!partition.certified);
        prop_assert!(!partition.certified_pure);
        prop_assert_eq!(partition.derived_level, PurityLevel::UnscopedImpure);
        prop_assert!(partition.used_pure.is_disjoint(&partition.used_impure));
        let union: BTreeSet<String> = partition
            .used_pure
            .union(&partition.used_impure)
            .cloned()
            .collect();
        prop_assert_eq!(union, used);
        prop_assert_eq!(partition.impurities.len(), partition.used_impure.len());
    }

    /// Static catalog projections yield deterministic canonical bytes and digests,
    /// and valid Ed25519 signatures verify under `SignedManifest::verify_signature`.
    #[test]
    fn static_projection_digest_determinism_and_signed_manifest_verify(
        idx in 0usize..PROVIDER_REGISTRY.ordered_names().len(),
        seed in prop::array::uniform32(any::<u8>()),
    ) {
        let names = PROVIDER_REGISTRY.ordered_names();
        let Some(name) = names.get(idx).copied() else {
            prop_assert!(false, "index must be in bounds");
            return Ok(());
        };
        let Some(manifest) = PROVIDER_REGISTRY.get(name) else {
            prop_assert!(false, "ordered name must resolve in PROVIDER_REGISTRY");
            return Ok(());
        };

        let mut decl = project_static(manifest);
        let key = SigningKey::from_bytes(&seed);
        decl.provider = ProviderIdentity::from_verifying_key(&key.verifying_key());

        let bytes_a = decl.canonical_bytes();
        let bytes_b = decl.canonical_bytes();
        prop_assert_eq!(bytes_a, bytes_b);

        let digest_a = decl.digest();
        let digest_b = decl.digest();
        prop_assert_eq!(&digest_a, &digest_b);
        prop_assert!(!digest_a.is_empty());

        let signed = SignedManifest::sign(decl, &key);
        prop_assert!(signed.verify_signature().is_ok());
    }

    /// `roc_cap_req` empty-surface and non-empty generation invariants stay consistent
    /// across `generate_cap_req`, `generate_cap_result`, and `compose_capability_declarations`.
    #[test]
    fn roc_cap_req_generation_matches_purity_contract(
        purity in arb_purity_level(),
        caps in arb_catalog_subset(),
    ) {
        let atoms: Vec<CapExpr> = caps.iter().map(|c| CapExpr::atom(c.clone())).collect();
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AllOf(atoms),
            optional: vec![],
        };

        let req_res = generate_cap_req(&doc, purity);
        let res_res = generate_cap_result(&doc, purity);
        let comp_res = compose_capability_declarations(&doc, purity);

        if caps.is_empty() {
            if purity == PurityLevel::L1Pure {
                let Ok(req) = req_res else {
                    prop_assert!(false, "empty L1Pure generate_cap_req must succeed");
                    return Ok(());
                };
                let Ok(res) = res_res else {
                    prop_assert!(false, "empty L1Pure generate_cap_result must succeed");
                    return Ok(());
                };
                let Ok(comp) = comp_res else {
                    prop_assert!(false, "empty L1Pure compose_capability_declarations must succeed");
                    return Ok(());
                };
                prop_assert!(req.is_empty());
                prop_assert!(res.is_empty());
                prop_assert!(comp.is_none());
            } else {
                prop_assert!(req_res.is_err());
                prop_assert!(res_res.is_err());
                prop_assert!(comp_res.is_err());
            }
        } else {
            // compose_capability_declarations additionally requires
            // result metadata for every cap, so it can refuse where
            // generate_cap_req alone succeeds; success must coincide
            // in the other direction.
            prop_assert!(comp_res.is_err() || req_res.is_ok());
            if let (Ok(req), Ok(res), Ok(Some(comp))) = (req_res, res_res, comp_res) {
                prop_assert_eq!(comp.cap_req, req);
                prop_assert_eq!(comp.cap_result, res);
            }
        }
    }
}

#[test]
fn declaration_registry_static_catalog_matches_world_default_ceiling() {
    let mut reg = DeclarationRegistry::new();
    let digests = reg.load_static_catalog(&PROVIDER_REGISTRY);
    assert!(!digests.is_empty());
    assert_eq!(reg.default_ceiling_names(), default_ceiling_names());
}
