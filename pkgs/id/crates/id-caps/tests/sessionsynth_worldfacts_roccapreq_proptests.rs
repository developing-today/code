//! Property-based tests for `session_synth::synth`, `world_facts`, and `roc_cap_req`.
//!
//! ABI boundary note (Refs #20792, #20785): Host-side Rust property tests
//! exercising `roc_world_platform_declaration` (schema/ABI version 1),
//! `SignedWorldFacts`, `narrow_client_offers`, and `roc_cap_req`
//! (`generate_cap_req`, `generate_cap_result`,
//! `compose_capability_declarations`). Exposes no `extern "C"` FFI symbols
//! or Wasm32 guest ABI shims; aligns with
//! `pkgs/id/examples/roc-world/ABI.md` and
//! `pkgs/id/examples/roc-world/platform.roc`.

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_caps::cap_expr::{CapExpr, CapOfferSet, CapRequirementsDoc, ParamVal};
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::roc_world_platform_declaration;
use id_caps::roc_cap_req::{
    compose_capability_declarations, generate_cap_req, generate_cap_result,
};
use id_caps::session_synth::synth::{intersect_offer_sets, narrow_client_offers};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts, WorldFactsRefusal, validate_world_facts,
};
use proptest::prelude::*;

fn offer_set_with_kv(max_keys: u64, max_item_bytes: u64) -> CapOfferSet {
    let mut params = BTreeMap::new();
    params.insert("max_keys".to_owned(), ParamVal::Int(max_keys as i64));
    params.insert(
        "max_item_bytes".to_owned(),
        ParamVal::Int(max_item_bytes as i64),
    );
    let mut caps = BTreeMap::new();
    caps.insert("kv.get".to_owned(), params);
    CapOfferSet { caps }
}

proptest! {
    #[test]
    fn intersect_offer_sets_kv_is_commutative_and_takes_min_bounds(
        a_keys in 1_u64..=10_000,
        b_keys in 1_u64..=10_000,
        a_bytes in 1_u64..=65_536,
        b_bytes in 1_u64..=65_536,
    ) {
        let a = offer_set_with_kv(a_keys, a_bytes);
        let b = offer_set_with_kv(b_keys, b_bytes);
        let ab = intersect_offer_sets(&a, &b, None, &PROVIDER_REGISTRY);
        let ba = intersect_offer_sets(&b, &a, None, &PROVIDER_REGISTRY);
        prop_assert!(ab.is_ok());
        prop_assert_eq!(&ab, &ba);
        if let Ok(out) = ab {
            let kv = out.caps.get("kv.get");
            prop_assert!(kv.is_some());
            if let Some(params) = kv {
                prop_assert_eq!(params.get("max_keys"), Some(&ParamVal::Int(a_keys.min(b_keys) as i64)));
                prop_assert_eq!(params.get("max_item_bytes"), Some(&ParamVal::Int(a_bytes.min(b_bytes) as i64)));
            }
        }
    }

    #[test]
    fn narrow_client_offers_rejects_unoffered_capability(
        key_byte in 1_u8..=250,
    ) {
        let key = SigningKey::from_bytes(&[key_byte; 32]);
        let platform = roc_world_platform_declaration(
            ProviderIdentity::from_verifying_key(&key.verifying_key()),
            1,
            1_700_000_000,
        );
        let mut ceilings = BTreeMap::new();
        ceilings.insert("exec.python".to_owned(), BTreeMap::new());
        let offer = CapOfferSet { caps: ceilings };
        let res = narrow_client_offers(&platform, Some(&offer), &PROVIDER_REGISTRY);
        prop_assert!(res.is_err());
    }

    #[test]
    fn signed_world_facts_round_trip_and_validate(
        op_byte in 1_u8..=200,
        plat_byte in 1_u8..=200,
        epoch in 2_u64..=10_000,
        issued_at in 1_700_000_000_u64..=1_800_000_000,
        ttl in 1_u64..=86_400,
        policy_idx in 0_usize..=2,
    ) {
        let op_key = SigningKey::from_bytes(&[op_byte; 32]);
        let plat_key = SigningKey::from_bytes(&[plat_byte; 32]);
        let platform = roc_world_platform_declaration(
            ProviderIdentity::from_verifying_key(&plat_key.verifying_key()),
            1,
            1_700_000_000,
        );
        let policy = match policy_idx {
            0 => PersistencePolicy::Ephemeral,
            1 => PersistencePolicy::LocalDurable,
            _ => PersistencePolicy::ReplicatedDurable,
        };
        let facts = WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: "proptest-world".to_owned(),
            operator: ProviderIdentity::from_verifying_key(&op_key.verifying_key()),
            epoch,
            ruleset: "standard".to_owned(),
            exercised_capabilities: vec!["world.info".to_owned()],
            persistence_policy: policy,
            platform_digest: platform.digest(),
            issued_at,
            expires_at: Some(issued_at + ttl),
        };
        let signed = SignedWorldFacts::sign(facts.clone(), &op_key);
        let wire = signed.to_bytes();
        let decoded = SignedWorldFacts::from_bytes(&wire);
        prop_assert_eq!(decoded, Ok(signed.clone()));
        prop_assert_eq!(signed.verify_signature(), Ok(()));
        prop_assert_eq!(validate_world_facts(&facts, &platform, Some(epoch - 1)), Ok(()));
        prop_assert_eq!(
            validate_world_facts(&facts, &platform, Some(epoch)),
            Err(WorldFactsRefusal::EpochNotForward {
                previous: epoch,
                offered: epoch,
            })
        );
    }

    #[test]
    fn roc_cap_req_is_order_independent_and_rejects_empty_non_pure(
        reverse in any::<bool>(),
    ) {
        let caps = if reverse {
            vec!["random.u64", "time.now"]
        } else {
            vec!["time.now", "random.u64"]
        };
        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(caps.into_iter().map(CapExpr::atom).collect()),
            optional: vec![],
        };
        let canonical = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(vec![CapExpr::atom("time.now"), CapExpr::atom("random.u64")]),
            optional: vec![],
        };
        let req_a = generate_cap_req(&doc, PurityLevel::UnscopedImpure);
        let req_b = generate_cap_req(&canonical, PurityLevel::UnscopedImpure);
        prop_assert!(req_a.is_ok() && req_b.is_ok());
        if let (Ok(a), Ok(b)) = (req_a, req_b) {
            prop_assert_eq!(a, b);
        }
        let res_a = generate_cap_result(&doc, PurityLevel::UnscopedImpure);
        let res_b = generate_cap_result(&canonical, PurityLevel::UnscopedImpure);
        prop_assert!(res_a.is_ok() && res_b.is_ok());
        if let (Ok(a), Ok(b)) = (res_a, res_b) {
            prop_assert_eq!(a, b);
        }
        let empty = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(vec![]),
            optional: vec![],
        };
        let pure_composed = compose_capability_declarations(&empty, PurityLevel::L1Pure);
        prop_assert!(matches!(pure_composed, Ok(None)));
        prop_assert!(compose_capability_declarations(&empty, PurityLevel::UnscopedImpure).is_err());
    }
}
