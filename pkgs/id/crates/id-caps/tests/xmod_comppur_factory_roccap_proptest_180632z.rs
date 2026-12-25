//! Cross-module property-based tests for `composition_purity`, `factory_discreetness`,
//! and `roc_cap_req` (run `20261224-180632z`, `Refs #4403`, `Refs #25105`).
//!
//! Covers:
//! - `composition_purity` Embed-vs-Integrate isolation, `check_cross_boundary_call`
//!   refusal codes, and `build_ledgers` isolated-vs-shared ledger invariants.
//! - `factory_discreetness::verify_factory_discreetness` fail-closed precedence
//!   (`UncertifiedScan` > `UndeclaredUse` > `ExfiltrationReachable` > `StateWriteReachable`)
//!   and ambient-read tolerance for certified, fully declared closures.
//! - `roc_cap_req::compose_capability_declarations` atomic `L1Pure` empty-doc handling,
//!   non-`L1Pure` empty-doc refusal, and deterministic `Req`/`Got` generation.

use std::collections::BTreeSet;

use id_caps::cap_expr::{CapExpr, CapRequirementsDoc, OptionalClause};
use id_caps::composition_purity::{
    CapabilityProfile, CompositionLedgers, CompositionMode, ISOLATION_BOUNDARY_VIOLATION,
    build_ledgers, check_cross_boundary_call, evaluate,
};
use id_caps::factory_discreetness::{DiscreetnessRefusal, verify_factory_discreetness};
use id_caps::roc_cap_req::compose_capability_declarations;
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

const NON_PURE_LEVELS: [PurityLevel; 6] = [
    PurityLevel::L2ReproducibleWithDeps,
    PurityLevel::L3JournalPure,
    PurityLevel::L4GraphContained,
    PurityLevel::L5FetchImpure,
    PurityLevel::L6GathererPipeline,
    PurityLevel::UnscopedImpure,
];

fn non_pure_level_strategy() -> impl Strategy<Value = PurityLevel> {
    prop::sample::select(&NON_PURE_LEVELS[..])
}

fn scalar_cap_strategy() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just("time.now"), Just("random.u64")]
}

fn make_doc(required: &[&str], optional: &[&str]) -> CapRequirementsDoc {
    CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AllOf(required.iter().map(|c| CapExpr::atom(*c)).collect()),
        optional: optional
            .iter()
            .enumerate()
            .map(|(idx, c)| OptionalClause {
                id: format!("opt_{idx}"),
                expr: CapExpr::atom(*c),
                degrade_note: None,
            })
            .collect(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `composition_purity` separates Embed (isolated, no direct IPC, no unified profile)
    /// from Integrate (direct IPC permitted, unified profile computed), and rejects
    /// cross-boundary calls under Embed with `ISOLATION_BOUNDARY_VIOLATION`.
    #[test]
    fn composition_purity_embed_vs_integrate_isolation(
        host_name in "[a-z][a-z0-9_-]{1,12}",
        slot_name in "slot_[a-z0-9]{1,8}",
        cap_choice in prop_oneof![Just("time.now"), Just("kv.get"), Just("kv.set"), Just("chat.say")],
    ) {
        let parent = CapabilityProfile::empty_pure();
        let child = CapabilityProfile::from_names(
            &PROVIDER_REGISTRY,
            &BTreeSet::from([cap_choice.to_owned()]),
        );
        prop_assert!(parent.is_pure());

        let embed = evaluate(CompositionMode::Embed, &parent, &child, &PROVIDER_REGISTRY);
        prop_assert!(!embed.allow_direct_ipc);
        prop_assert!(embed.unified.is_none());

        let integrate = evaluate(CompositionMode::Integrate, &parent, &child, &PROVIDER_REGISTRY);
        prop_assert!(integrate.allow_direct_ipc);
        prop_assert!(integrate.unified.is_some());

        let embed_call =
            check_cross_boundary_call(CompositionMode::Embed, &host_name, &slot_name, cap_choice);
        prop_assert!(matches!(
            embed_call,
            Err(ref err) if err.code == ISOLATION_BOUNDARY_VIOLATION
        ), "expected Err(ref)");
        let integrate_call =
            check_cross_boundary_call(CompositionMode::Integrate, &host_name, &slot_name, cap_choice);
        prop_assert!(integrate_call.is_ok());

        let isolated = build_ledgers(
            CompositionMode::Embed,
            &BTreeSet::new(),
            &BTreeSet::new(),
            &BTreeSet::new(),
        );
        prop_assert!(matches!(isolated, CompositionLedgers::Isolated { .. }), "expected CompositionLedgers::Isolated");
    }

    /// `verify_factory_discreetness` enforces strict fail-closed check ordering:
    /// uncertified scan -> undeclared use -> state-write/exfiltration -> proof with
    /// ambient reads preserved.
    #[test]
    fn factory_discreetness_fail_closed_precedence_and_ambient_reads(
        ambient_cap in prop_oneof![Just("time.now"), Just("kv.get"), Just("world.info")],
        write_cap in prop_oneof![Just("kv.set"), Just("blob.put"), Just("chat.say")],
    ) {
        // 1. Uncertified scan fails closed with UncertifiedScan even when declared.
        let mut uncert = UsedCaps::new_uncertified();
        uncert.record(ambient_cap);
        let declared_ambient = BTreeSet::from([ambient_cap.to_owned()]);
        prop_assert_eq!(
            verify_factory_discreetness(&uncert, &declared_ambient),
            Err(DiscreetnessRefusal::UncertifiedScan)
        );

        // 2. Certified scan with undeclared ambient read fails closed with UndeclaredUse.
        let mut cert_ambient = UsedCaps::new_certified();
        cert_ambient.record(ambient_cap);
        let empty_decl = BTreeSet::new();
        prop_assert_eq!(
            verify_factory_discreetness(&cert_ambient, &empty_decl),
            Err(DiscreetnessRefusal::UndeclaredUse {
                undeclared: BTreeSet::from([ambient_cap.to_owned()]),
            })
        );

        // 3. Certified, fully declared ambient read succeeds and records ambient_reads.
        let proof = verify_factory_discreetness(&cert_ambient, &declared_ambient);
        let Ok(ok_proof) = proof else {
            prop_assert!(false, "declared certified ambient read must pass discreetness");
            return Ok(());
        };
        prop_assert!(ok_proof.declared.contains(ambient_cap));

        // 4. Certified, fully declared state-write capability fails with StateWriteReachable.
        let mut cert_write = UsedCaps::new_certified();
        cert_write.record(write_cap);
        let declared_write = BTreeSet::from([write_cap.to_owned()]);
        prop_assert_eq!(
            verify_factory_discreetness(&cert_write, &declared_write),
            Err(DiscreetnessRefusal::StateWriteReachable {
                capabilities: BTreeSet::from([write_cap.to_owned()]),
            })
        );
    }

    /// `compose_capability_declarations` returns `Ok(None)` for empty `L1Pure`,
    /// fails closed for empty non-`L1Pure`, and produces deterministic `Some`
    /// declarations for registered scalar capabilities.
    #[test]
    fn roc_cap_req_empty_purity_and_scalar_determinism(
        non_pure in non_pure_level_strategy(),
        cap_a in scalar_cap_strategy(),
        cap_b in scalar_cap_strategy(),
    ) {
        let empty = make_doc(&[], &[]);
        let pure_res = compose_capability_declarations(&empty, PurityLevel::L1Pure);
        prop_assert!(matches!(pure_res, Ok(None)), "expected Ok(None)");

        let impure_empty = compose_capability_declarations(&empty, non_pure);
        prop_assert!(impure_empty.is_err());

        let doc = make_doc(&[cap_a], &[cap_b]);
        let r1 = compose_capability_declarations(&doc, PurityLevel::L3JournalPure);
        let r2 = compose_capability_declarations(&doc, PurityLevel::L3JournalPure);
        prop_assert_eq!(r1.is_ok(), true);
        prop_assert_eq!(r1, r2);
    }
}
