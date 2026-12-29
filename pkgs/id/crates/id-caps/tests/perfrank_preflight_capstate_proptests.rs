//! ABI.md drift-audit note (2026-12-27, Refs #20792, Refs #20785):
//! Pure safe Rust `proptest` suite covering `performance_rank`, `preflight`,
//! and `cap_state` (`CapStateEvent`) with zero `unsafe`, FFI exports, or Roc
//! host ABI shims. Verified zero drift against `pkgs/id/examples/roc-world/ABI.md`
//! and `pkgs/id/examples/roc-web-wasm/ABI.md`.
//!
//! Property-based tests for `performance_rank`, `preflight`, and `cap_state`.
//!
//! Covers performance classification monotonicity and trust-tier shield policy,
//! three-sided preflight fail-closed and non-blocking over-declaration rules,
//! and `CapStateEvent` JSON serialization round-trips and schema rejection.

use std::collections::BTreeSet;

use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext,
    evaluate_requirements,
};
use id_caps::cap_state::{CAP_STATE_KIND, CAP_STATE_VERSION, CapStateError, CapStateEvent};
use id_caps::performance_rank::{
    PerformanceMeasurement, PerformanceRank, PetnameTrust, ShieldAction, classify, shield_action,
    shield_decision,
};
use id_caps::preflight::{
    CompoundDisclosure, DeclaredSide, DisagreementKind, OfferedSide, ScannedSide, preflight,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn arb_rank() -> impl Strategy<Value = PerformanceRank> {
    prop_oneof![
        Just(PerformanceRank::Excellent),
        Just(PerformanceRank::Good),
        Just(PerformanceRank::Medium),
        Just(PerformanceRank::Poor),
        Just(PerformanceRank::VeryPoor),
    ]
}

fn arb_trust() -> impl Strategy<Value = PetnameTrust> {
    prop_oneof![
        Just(PetnameTrust::Trusted),
        Just(PetnameTrust::Known),
        Just(PetnameTrust::Stranger),
        Just(PetnameTrust::Untrusted),
    ]
}

fn arb_measurement() -> impl Strategy<Value = PerformanceMeasurement> {
    (any::<u64>(), any::<u64>(), any::<u64>(), any::<u64>()).prop_map(
        |(wasm_memory_bytes, per_tick_fuel, blob_download_bytes, media_complexity)| {
            PerformanceMeasurement {
                wasm_memory_bytes,
                per_tick_fuel,
                blob_download_bytes,
                media_complexity,
            }
        },
    )
}

proptest! {
    #[test]
    fn performance_rank_is_monotone_and_shield_policy_matches_trust_tiers(
        m in arb_measurement(),
        d_mem in 0u64..1_000_000_000,
        d_fuel in 0u64..1_000_000_000,
        d_blob in 0u64..1_000_000_000,
        d_media in 0u64..1_000_000,
        min_rank in arb_rank(),
        trust in arb_trust(),
    ) {
        let r1 = classify(&m);
        let heavier = PerformanceMeasurement {
            wasm_memory_bytes: m.wasm_memory_bytes.saturating_add(d_mem),
            per_tick_fuel: m.per_tick_fuel.saturating_add(d_fuel),
            blob_download_bytes: m.blob_download_bytes.saturating_add(d_blob),
            media_complexity: m.media_complexity.saturating_add(d_media),
        };
        let r2 = classify(&heavier);
        prop_assert!(r1 <= r2);

        let dec = shield_decision(&m, min_rank, trust);
        prop_assert_eq!(dec.rank, r1);
        prop_assert_eq!(dec.action, shield_action(r1, min_rank, trust));
        if r1 <= min_rank {
            prop_assert_eq!(dec.action, ShieldAction::Show);
        } else {
            let expected = match trust {
                PetnameTrust::Trusted => ShieldAction::Degrade,
                PetnameTrust::Known => ShieldAction::SubstituteFallback,
                PetnameTrust::Stranger | PetnameTrust::Untrusted => ShieldAction::Block,
            };
            prop_assert_eq!(dec.action, expected);
        }
    }

    #[test]
    fn preflight_fails_closed_on_uncertified_and_allows_offered_overdeclaration(
        certified in any::<bool>(),
        extra_offered_cap in any::<bool>(),
        missing_component in any::<bool>(),
    ) {
        let mut declared_caps = BTreeSet::new();
        declared_caps.insert("kv.get".to_owned());
        if extra_offered_cap {
            declared_caps.insert("kv.set".to_owned());
        }

        let mut declared_comps = BTreeSet::new();
        if missing_component {
            declared_comps.insert("missing-comp".to_owned());
        }

        let mut scanned_caps = BTreeSet::new();
        scanned_caps.insert("kv.get".to_owned());

        let mut offered_caps = BTreeSet::new();
        offered_caps.insert("kv.get".to_owned());
        offered_caps.insert("kv.set".to_owned());

        let declared = DeclaredSide {
            capabilities: declared_caps,
            components: declared_comps,
        };
        let scanned = ScannedSide {
            capabilities: scanned_caps,
            certified,
        };
        let offered = OfferedSide {
            capabilities: offered_caps,
            components: BTreeSet::new(),
        };

        let report = preflight(&declared, &scanned, &offered);
        prop_assert_eq!(report.passes(), certified && !missing_component);
        if !certified {
            prop_assert!(report
                .disagreements
                .iter()
                .any(|d| d.kind == DisagreementKind::ScanUncertified));
        }
        if missing_component {
            prop_assert!(report
                .disagreements
                .iter()
                .any(|d| d.kind == DisagreementKind::ComponentNotOffered));
        }
        if extra_offered_cap {
            prop_assert!(report
                .disagreements
                .iter()
                .any(|d| d.kind == DisagreementKind::DeclaredNotScanned));
        }
        prop_assert!(!DisagreementKind::DeclaredNotScanned.is_blocking());
        prop_assert!(!CompoundDisclosure::ScopedFsPlusHttp.code().is_empty());
        prop_assert!(!CompoundDisclosure::ScopedFsPlusHttp.message().is_empty());
    }

    #[test]
    fn cap_state_event_json_roundtrip_and_schema_validation(
        release_digest in "[a-f0-9]{4,16}",
        bad_ver in 2u32..100,
        bad_kind in "wrong_[a-z]{1,10}",
    ) {
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::atom("kv.get"),
            optional: Vec::new(),
        };
        let offers = CapOfferSet::from_names(["kv.get"]);
        let denied = BTreeSet::new();
        let ctx = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: &offers,
            client_offers: &offers,
            user_denied: &denied,
            release_digest: &release_digest,
        };
        let outcome = evaluate_requirements(&doc, &ctx);
        let Some(event) = CapStateEvent::from_outcome(&outcome) else {
            prop_assert!(false, "satisfied outcome must yield CapStateEvent");
            return Ok(());
        };
        prop_assert_eq!(event.kind.as_str(), CAP_STATE_KIND);
        prop_assert_eq!(event.version, CAP_STATE_VERSION);
        prop_assert!(event.cap_granted("kv.get"));
        prop_assert!(!event.cap_granted("kv.set"));

        let Ok(json) = event.to_json() else {
            prop_assert!(false, "CapStateEvent::to_json must succeed");
            return Ok(());
        };
        let Ok(parsed) = CapStateEvent::from_json(&json) else {
            prop_assert!(false, "CapStateEvent::from_json must round-trip");
            return Ok(());
        };
        prop_assert_eq!(parsed, event.clone());

        // Wrong kind rejected with WrongKind.
        let mut wrong_kind = event.clone();
        wrong_kind.kind = bad_kind.clone();
        if let Ok(bad_json) = wrong_kind.to_json() {
            prop_assert!(matches!(
                CapStateEvent::from_json(&bad_json),
                Err(CapStateError::WrongKind(k)) if k == bad_kind
            ));
        }

        // Wrong version rejected with UnsupportedVersion.
        let mut wrong_ver = event;
        wrong_ver.version = bad_ver;
        if let Ok(bad_json) = wrong_ver.to_json() {
            prop_assert!(matches!(
                CapStateEvent::from_json(&bad_json),
                Err(CapStateError::UnsupportedVersion(v)) if v == bad_ver
            ));
        }
    }
}
