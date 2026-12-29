//! Cross-module property-based tests for `revocation_freshness` and `pinned_deps`.
//!
//! Producer run: 2026-12-26T13:55:04Z (2026-12-26T07:55:04-06:00 America/Chicago)
//! Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! Seed: Gemini|2026-12-26T13:55:04Z|2026-12-26T07:55:04-06:00
//! Refs #4403, Refs #25105

use id_caps::pinned_deps::{
    MAX_DEP_NAME_BYTES, PinnedDepError, PinnedDeps, RequirementStatus, UrlImport,
};
use id_caps::revocation_freshness::{
    FreshnessContract, FreshnessRefusal, NamespaceContracts, PolicyPosition, decide,
};
use id_core::freshness::{Frontier, InputFrontier, InputId};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use proptest::prelude::*;

fn rel_frontier(name: &str, checkpoint: u64) -> Frontier {
    Frontier::from_inputs(vec![(
        InputId::new(name),
        InputFrontier::relation(checkpoint),
    )])
}

proptest! {
    #[test]
    fn freshness_max_age_boundary_and_future_clock_fail_closed(
        max_age in 0u64..10_000u64,
        confirmed_at in 0u64..1_000_000u64,
        now in 0u64..1_000_000u64,
        checkpoint in 0u64..1_000u64,
    ) {
        let contract = FreshnessContract::max_age(max_age);
        prop_assert!(contract.is_fail_closed());
        prop_assert_eq!(contract.max_age_secs(), Some(max_age));

        let pos = PolicyPosition::confirmed(rel_frontier("revocations", checkpoint), confirmed_at);
        let decision = decide("ns", &contract, &pos, now);
        if confirmed_at > now {
            prop_assert!(decision.is_refused());
            prop_assert!(matches!(
                decision.refusal(),
                Some(FreshnessRefusal::ConfirmedInFuture { .. })
            ), "expected ConfirmedInFuture");
            if let Some(refusal) = decision.refusal() {
                prop_assert!(refusal.is_temporal());
                prop_assert!(!refusal.is_frontier_mismatch());
            }
        } else if now - confirmed_at > max_age {
            prop_assert!(decision.is_refused());
            prop_assert!(matches!(decision.refusal(), Some(FreshnessRefusal::Stale { .. })), "expected Stale");
        } else {
            prop_assert!(decision.is_served());
            if let Some(read_pos) = decision.position() {
                prop_assert_eq!(read_pos.age_secs, Some(now - confirmed_at));
            }
        }
    }

    #[test]
    fn freshness_at_least_and_stricter_of_relation_order(
        req_a in 0u64..500u64,
        req_b in 0u64..500u64,
        observed in 0u64..500u64,
        now in 100u64..10_000u64,
    ) {
        let ca = FreshnessContract::at_least(rel_frontier("revocations", req_a));
        let cb = FreshnessContract::at_least(rel_frontier("revocations", req_b));
        let combined = ca.stricter_of(&cb);
        prop_assert!(combined.is_ok());
        if let Ok(strict) = combined {
            let needed = req_a.max(req_b);
            let pos = PolicyPosition::unconfirmed(rel_frontier("revocations", observed));
            let dec = decide("policies", &strict, &pos, now);
            if observed >= needed {
                prop_assert!(dec.is_served());
            } else {
                prop_assert!(dec.is_refused());
                prop_assert!(matches!(dec.refusal(), Some(FreshnessRefusal::Behind { .. })), "expected Behind");
                if let Some(refusal) = dec.refusal() {
                    prop_assert!(refusal.is_frontier_mismatch());
                    prop_assert!(!refusal.is_temporal());
                }
            }
        }
    }

    #[test]
    fn namespace_contracts_declare_undeclare_and_default_fallback(
        ns in "[a-z][a-z0-9_-]{1,12}",
        max_age in 1u64..3_600u64,
    ) {
        let mut table = NamespaceContracts::new();
        prop_assert_eq!(table.declared_count(), 0);
        prop_assert!(!table.is_declared(&ns));
        prop_assert_eq!(table.contract_for(&ns), table.default_contract());

        table.declare(&ns, FreshnessContract::max_age(max_age));
        prop_assert!(table.is_declared(&ns));
        prop_assert_eq!(table.declared_count(), 1);
        prop_assert_eq!(table.contract_for(&ns).max_age_secs(), Some(max_age));

        let removed = table.undeclare(&ns);
        prop_assert!(removed.is_some());
        prop_assert!(!table.is_declared(&ns));
        prop_assert_eq!(table.declared_count(), 0);
    }

    #[test]
    fn pinned_deps_verify_closure_determinism_and_url_import_status(
        dep_name in "[a-z][a-z0-9_-]{1,20}",
        dep_bytes in prop::collection::vec(any::<u8>(), 1..64),
        prog_bytes in prop::collection::vec(any::<u8>(), 1..32),
        corrupt_byte in 1u8..=255u8,
    ) {
        prop_assert!(dep_name.len() <= MAX_DEP_NAME_BYTES);
        let dispatch = ProfileDispatch::default();

        let dep_id_res = ContentId::of_bytes(HashProfile::RawBlake3_256, &dep_bytes);
        let prog_id_res = ContentId::of_bytes(HashProfile::RawBlake3_256, &prog_bytes);
        prop_assert!(dep_id_res.is_ok());
        prop_assert!(prog_id_res.is_ok());

        if let (Ok(dep_id), Ok(prog_id)) = (dep_id_res, prog_id_res) {
            let deps_res = PinnedDeps::new(vec![(dep_name.clone(), dep_id)]);
            prop_assert!(deps_res.is_ok());
            if let Ok(deps) = deps_res {
                let c1 = deps.verify(&prog_id, &dispatch, |cid| {
                    if *cid == dep_id { Some(dep_bytes.clone()) } else { None }
                });
                let c2 = deps.verify(&prog_id, &dispatch, |cid| {
                    if *cid == dep_id { Some(dep_bytes.clone()) } else { None }
                });
                prop_assert!(c1.is_ok());
                prop_assert!(c2.is_ok());
                if let (Ok(v1), Ok(v2)) = (c1, c2) {
                    prop_assert_eq!(v1.closure_key(), v2.closure_key());
                    let reader = v1.dep_read();
                    prop_assert_eq!(reader.by_name(&dep_name), Some(dep_bytes.as_slice()));
                    prop_assert_eq!(reader.by_digest(&dep_id), Some(dep_bytes.as_slice()));
                }

                // Missing dependency bytes -> PinnedDepError::Missing.
                let missing = deps.verify(&prog_id, &dispatch, |_| None);
                prop_assert!(matches!(missing, Err(PinnedDepError::Missing { .. })), "expected Missing");

                // Tampered dependency bytes -> PinnedDepError::Mismatch.
                let mut tampered = dep_bytes.clone();
                tampered[0] ^= corrupt_byte;
                let mismatch = deps.verify(&prog_id, &dispatch, |cid| {
                    if *cid == dep_id { Some(tampered.clone()) } else { None }
                });
                prop_assert!(matches!(mismatch, Err(PinnedDepError::Mismatch { .. })), "expected Mismatch");

                // UrlImport starts DeclaredNotChecked, fails closed on tampered bytes,
                // and transitions to Verified only on matching bytes.
                let pin_text = dep_id.to_string();
                let url = format!("https://example.invalid/{dep_name}.roc");
                let import_res = UrlImport::new(&url, &pin_text);
                prop_assert!(import_res.is_ok());
                if let Ok(mut import) = import_res {
                    prop_assert_eq!(import.url(), url.as_str());
                    prop_assert_eq!(import.status(), RequirementStatus::DeclaredNotChecked);
                    let bad = import.verify(&dispatch, &tampered);
                    prop_assert!(matches!(bad, Err(PinnedDepError::Mismatch { .. })), "expected Mismatch");
                    prop_assert_eq!(import.status(), RequirementStatus::DeclaredNotChecked);
                    let ok = import.verify(&dispatch, &dep_bytes);
                    prop_assert!(ok.is_ok());
                    prop_assert_eq!(import.status(), RequirementStatus::Verified);
                }
            }
        }
    }
}
