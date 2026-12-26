//! Cross-module property-based invariants for `conformance_kit`,
//! `factory_discreetness`, and `roc_cap_req`
//! (Run 67, 2026-12-25T01:07:17Z, Refs #20785, Refs #4403).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_expr::{CAP_EXPR_SCHEMA_VERSION, CapExpr, CapRequirementsDoc};
use id_caps::conformance_kit::{ConformanceSuite, run_core_conformance_kit};
use id_caps::factory_discreetness::{
    DiscreetnessRefusal, sense_key_projection, verify_factory_discreetness,
};
use id_caps::roc_cap_req::{
    compose_capability_declarations, generate_cap_req, generate_cap_result, request_tag_name,
    result_tag_name,
};
use id_caps::session_synth::platforms::{BuiltinSurface, default_surface_identity};
use id_caps::used_caps::{PurityPartition, UsedCaps};
use id_caps::cap_profile::CapName;
use id_caps::world_caps::{ImpurityKind, PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

fn arb_surface_idx() -> impl Strategy<Value = usize> {
    0usize..6usize
}

fn arb_pure_subset() -> impl Strategy<Value = BTreeSet<String>> {
    prop::sample::subsequence(vec!["Ui", "Line", "RocJson", "RocText"], 0..=4)
        .prop_map(|v| v.into_iter().map(str::to_owned).collect())
}

proptest! {
    #[test]
    fn conformance_kit_passes_for_all_builtin_surfaces_across_epochs(
        surface_idx in arb_surface_idx(),
        epoch in 1u64..1000u64,
        issued_at in 1_700_000_000u64..1_800_000_000u64,
    ) {
        let surface = BuiltinSurface::ALL[surface_idx];
        let decl = surface.declaration(default_surface_identity(surface), epoch, issued_at);
        let report = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);
        prop_assert!(report.all_passed());
        prop_assert!(!report.by_suite(ConformanceSuite::C1CapabilityHonesty).is_empty());
        prop_assert!(!report.by_suite(ConformanceSuite::C3SpecializationHonesty).is_empty());
        prop_assert!(!report.by_suite(ConformanceSuite::C4PreflightExpressionOracle).is_empty());
        prop_assert!(!report.by_suite(ConformanceSuite::DeclarationMatrix).is_empty());
    }

    #[test]
    fn factory_discreetness_refuses_uncertified_and_sense_key_projects_pure_and_ambient_only(
        pure_caps in arb_pure_subset(),
        has_ambient_read in any::<bool>(),
        forbidden_kind in prop::option::of(prop_oneof![
            Just(ImpurityKind::StateWrite),
            Just(ImpurityKind::ExternalIo),
            Just(ImpurityKind::CrossAppBridge),
            Just(ImpurityKind::Unknown),
        ]),
    ) {
        // Any uncertified UsedCaps must fail closed in verify_factory_discreetness.
        let uc = UsedCaps::new(
            pure_caps.clone(),
            false,
            BTreeSet::from(["main".to_owned()]),
            false,
            BTreeSet::new(),
        )
        .expect("uncertified UsedCaps");
        prop_assert_eq!(
            verify_factory_discreetness(&uc, &pure_caps),
            Err(DiscreetnessRefusal::UncertifiedScan)
        );

        // Sense-key projection permits pure + AmbientRead, and refuses any write/exfil/unknown.
        let mut used_impure = BTreeSet::new();
        let mut impurities = BTreeMap::new();
        if has_ambient_read {
            used_impure.insert("time.now".to_owned());
            impurities.insert("time.now".to_owned(), ImpurityKind::AmbientRead);
        }
        if let Some(kind) = forbidden_kind {
            used_impure.insert("forbidden.cap".to_owned());
            impurities.insert("forbidden.cap".to_owned(), kind);
        }
        let partition = PurityPartition {
            used_pure: pure_caps.clone(),
            used_impure: used_impure.clone(),
            impurities,
            certified: true,
            certified_pure: used_impure.is_empty(),
            derived_level: PurityLevel::L1Pure,
        };

        let proj = sense_key_projection(&partition);
        if let Some(kind) = forbidden_kind {
            let err = proj.expect_err("non-read impurity must be refused");
            prop_assert_eq!(err.capability, "forbidden.cap");
            prop_assert_eq!(err.kind, kind);
        } else {
            let ok = proj.expect("pure + ambient read projects cleanly");
            let mut expected = pure_caps;
            if has_ambient_read {
                expected.insert("time.now".to_owned());
            }
            prop_assert_eq!(ok.read_only, expected);
        }
    }

    #[test]
    fn roc_cap_req_generates_closed_request_and_result_tags_deterministically(
        cap_str in prop::sample::select(vec!["time.now", "records.read", "chat.say", "chat.history"]),
    ) {
        let cap = CapName::parse(cap_str).expect("known catalog capability");
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::atom(cap_str),
            optional: vec![],
        };
        let purity = PurityLevel::L5FetchImpure;
        let composed = compose_capability_declarations(&doc, purity);
        if cap_str == "time.now" {
            let decls = composed
                .expect("valid composition")
                .expect("non-empty capability declarations");

            prop_assert!(decls.has_request_tag(cap));
            prop_assert!(decls.has_result_tag(cap));
            prop_assert!(decls.cap_req.contains(&request_tag_name(cap)));
            prop_assert!(decls.cap_result.contains(&result_tag_name(cap)));

            // Direct generators match composed output identically.
            prop_assert_eq!(generate_cap_req(&doc, purity).expect("req"), decls.cap_req);
            prop_assert_eq!(generate_cap_result(&doc, purity).expect("res"), decls.cap_result);
        } else {
            // Current contract (roc_cap_req.rs `generate_cap_result`,
            // world_caps.rs `roc_success_u64_field`): only `time.now`
            // and `random.u64` carry a proven typed result schema;
            // providers without result metadata fail closed and a
            // composition never returns a partial pair (production
            // tests `test_scalar_result_golden_and_unknown_schema_refusal`
            // and `unsupported_result_schema_never_returns_a_partial_pair`).
            prop_assert!(composed.is_err());
        }
    }
}
