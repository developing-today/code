//! Cross-module property-based tests for `roc_cap_req`, `used_caps`, and `declaration`.
//!
//! Run telemetry: `Gemini` | `2026-12-23T17:55:45Z` (`2026-12-23T11:55:45-06:00`).

use id_caps::cap_expr::{CapExpr, CapRequirementsDoc};
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::roc_cap_req::{
    compose_capability_declarations, generate_cap_req, generate_cap_result,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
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

fn empty_doc() -> CapRequirementsDoc {
    CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AllOf(vec![]),
        optional: vec![],
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn empty_surface_omits_module_only_at_l1_pure(purity in arb_purity_level()) {
        let doc = empty_doc();
        let req_res = generate_cap_req(&doc, purity);
        let res_res = generate_cap_result(&doc, purity);
        let comp_res = compose_capability_declarations(&doc, purity);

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
    }

    #[test]
    fn roc_cap_req_enforces_registry_purity_ceiling_and_order_invariance(
        purity in arb_purity_level(),
    ) {
        let time_min = PROVIDER_REGISTRY.min_purity_level_for_name("time.now");
        let fetch_min = PROVIDER_REGISTRY.min_purity_level_for_name("http.fetch");
        let combined_min = time_min.join(fetch_min);

        let doc_ab = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(vec![CapExpr::atom("time.now"), CapExpr::atom("http.fetch")]),
            optional: vec![],
        };
        let doc_ba = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(vec![CapExpr::atom("http.fetch"), CapExpr::atom("time.now")]),
            optional: vec![],
        };

        let out_ab = generate_cap_req(&doc_ab, purity);
        let out_ba = generate_cap_req(&doc_ba, purity);

        if purity < combined_min {
            prop_assert!(out_ab.is_err());
            prop_assert!(out_ba.is_err());
        } else {
            let Ok(src_ab) = out_ab else {
                prop_assert!(false, "generate_cap_req should succeed at or above combined min purity");
                return Ok(());
            };
            let Ok(src_ba) = out_ba else {
                prop_assert!(false, "generate_cap_req should succeed regardless of atom order");
                return Ok(());
            };
            prop_assert_eq!(src_ab.as_str(), src_ba.as_str());
            prop_assert!(src_ab.contains("CapReq :="));
        }
    }

    #[test]
    fn contract_version_compatibility_and_provider_identity_hex(
        major_a in 0u32..=16u32,
        minor_a in 0u32..=64u32,
        major_b in 0u32..=16u32,
        minor_b in 0u32..=64u32,
        raw_pk in any::<[u8; 32]>(),
    ) {
        let a = ContractVersion { major: major_a, minor: minor_a };
        let b = ContractVersion { major: major_b, minor: minor_b };

        prop_assert!(a.compatible_with(&a));
        if major_a != major_b {
            prop_assert!(!a.compatible_with(&b));
        }

        let id = ProviderIdentity(raw_pk);
        let hex = id.to_hex();
        prop_assert_eq!(hex.len(), 64);
        prop_assert!(hex.bytes().all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase()));
        prop_assert_eq!(hex, ProviderIdentity(raw_pk).to_hex());
    }
}
