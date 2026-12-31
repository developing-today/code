//! Property-based tests for `performance_rank` and `preflight_text`
//! (Refs #4403, Refs #25105).

use std::collections::BTreeSet;

use id_caps::cap_agreement::PreflightRefusal;
use id_caps::cap_expr::{ShortfallNode, ShortfallReason};
use id_caps::performance_rank::{
    PerformanceMeasurement, PerformanceRank, PetnameTrust, ShieldAction, classify, shield_action,
    shield_decision,
};
use id_caps::preflight::{DeclaredSide, OfferedSide, ScannedSide, preflight};
use id_caps::preflight_text::{render_compatibility, render_refusal};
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
    (
        0_u64..=(5_u64 << 30),
        0_u64..=6_000_000_u64,
        0_u64..=(600_u64 << 20),
        0_u64..=30_000_u64,
    )
        .prop_map(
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

fn arb_shortfall_reason() -> impl Strategy<Value = ShortfallReason> {
    prop_oneof![
        Just(ShortfallReason::NotOfferedByClient),
        Just(ShortfallReason::NotOfferedByHost),
        Just(ShortfallReason::DeniedByUser),
        Just(ShortfallReason::ParamNarrowingViolation),
        Just(ShortfallReason::IncompatibleMerge),
        Just(ShortfallReason::UnknownCapability),
        Just(ShortfallReason::UnknownParameter),
        Just(ShortfallReason::InvalidParameterType),
        Just(ShortfallReason::EmptyChoice),
        Just(ShortfallReason::DepthLimitExceeded),
        Just(ShortfallReason::NodeLimitExceeded),
    ]
}

proptest! {
    #[test]
    fn classify_is_monotonic_per_dimension(
        m in arb_measurement(),
        d_mem in 0_u64..=(2_u64 << 30),
        d_fuel in 0_u64..=2_000_000_u64,
        d_blob in 0_u64..=(200_u64 << 20),
        d_media in 0_u64..=10_000_u64,
    ) {
        let base = classify(&m);
        let heavier = PerformanceMeasurement {
            wasm_memory_bytes: m.wasm_memory_bytes.saturating_add(d_mem),
            per_tick_fuel: m.per_tick_fuel.saturating_add(d_fuel),
            blob_download_bytes: m.blob_download_bytes.saturating_add(d_blob),
            media_complexity: m.media_complexity.saturating_add(d_media),
        };
        prop_assert!(classify(&heavier) >= base);
    }

    #[test]
    fn classify_equals_worst_single_dimension(m in arb_measurement()) {
        let only_mem = classify(&PerformanceMeasurement {
            wasm_memory_bytes: m.wasm_memory_bytes,
            per_tick_fuel: 0,
            blob_download_bytes: 0,
            media_complexity: 0,
        });
        let only_fuel = classify(&PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: m.per_tick_fuel,
            blob_download_bytes: 0,
            media_complexity: 0,
        });
        let only_blob = classify(&PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: 0,
            blob_download_bytes: m.blob_download_bytes,
            media_complexity: 0,
        });
        let only_media = classify(&PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: 0,
            blob_download_bytes: 0,
            media_complexity: m.media_complexity,
        });
        let worst = only_mem.max(only_fuel).max(only_blob).max(only_media);
        prop_assert_eq!(classify(&m), worst);
    }

    #[test]
    fn shield_action_and_decision_respect_policy_table(
        m in arb_measurement(),
        minimum in arb_rank(),
        trust in arb_trust(),
    ) {
        let rank = classify(&m);
        let action = shield_action(rank, minimum, trust);
        if rank <= minimum {
            prop_assert_eq!(action, ShieldAction::Show);
        } else {
            let expected = match trust {
                PetnameTrust::Trusted => ShieldAction::Degrade,
                PetnameTrust::Known => ShieldAction::SubstituteFallback,
                PetnameTrust::Stranger | PetnameTrust::Untrusted => ShieldAction::Block,
            };
            prop_assert_eq!(action, expected);
        }
        let decision = shield_decision(&m, minimum, trust);
        prop_assert_eq!(decision.rank, rank);
        prop_assert_eq!(decision.minimum, minimum);
        prop_assert_eq!(decision.trust, trust);
        prop_assert_eq!(decision.action, action);
    }

    #[test]
    fn performance_rank_json_and_display_round_trip(
        m in arb_measurement(),
        rank in arb_rank(),
        trust in arb_trust(),
    ) {
        prop_assert_eq!(rank.to_string(), rank.as_str());
        let Ok(m_json) = serde_json::to_string(&m) else {
            return Err(TestCaseError::fail("failed to serialize PerformanceMeasurement"));
        };
        let Ok(m_back) = serde_json::from_str::<PerformanceMeasurement>(&m_json) else {
            return Err(TestCaseError::fail("failed to deserialize PerformanceMeasurement"));
        };
        prop_assert_eq!(m_back, m);

        let Ok(r_json) = serde_json::to_string(&rank) else {
            return Err(TestCaseError::fail("failed to serialize PerformanceRank"));
        };
        let Ok(r_back) = serde_json::from_str::<PerformanceRank>(&r_json) else {
            return Err(TestCaseError::fail("failed to deserialize PerformanceRank"));
        };
        prop_assert_eq!(r_back, rank);

        let Ok(t_json) = serde_json::to_string(&trust) else {
            return Err(TestCaseError::fail("failed to serialize PetnameTrust"));
        };
        let Ok(t_back) = serde_json::from_str::<PetnameTrust>(&t_json) else {
            return Err(TestCaseError::fail("failed to deserialize PetnameTrust"));
        };
        prop_assert_eq!(t_back, trust);
    }

    #[test]
    fn render_compatibility_is_order_invariant_and_newline_safe(
        declared_caps in prop::collection::btree_set("[a-z0-9._\n\r\t]{1,16}", 0..6),
        scanned_caps in prop::collection::btree_set("[a-z0-9._\n\r\t]{1,16}", 0..6),
        offered_caps in prop::collection::btree_set("[a-z0-9._]{1,16}", 0..6),
        certified in any::<bool>(),
    ) {
        let report = preflight(
            &DeclaredSide {
                capabilities: declared_caps,
                components: BTreeSet::new(),
            },
            &ScannedSide {
                capabilities: scanned_caps,
                certified,
            },
            &OfferedSide {
                capabilities: offered_caps,
                components: BTreeSet::new(),
            },
        );
        let rendered = render_compatibility(&report);
        let mut reversed = report.clone();
        reversed.disagreements.reverse();
        prop_assert_eq!(render_compatibility(&reversed), rendered.clone());

        if report.passes() {
            prop_assert!(rendered.starts_with("Capability compatibility passed.\n"));
        } else {
            prop_assert!(rendered.starts_with("Capability compatibility blocked.\n"));
        }
        // Header + at most 128 lines + optional omission line.
        prop_assert!(rendered.lines().count() <= 130);
    }

    #[test]
    fn render_refusal_handles_arbitrary_atoms_and_deep_trees(
        cap in ".{0,120}",
        param in prop::option::of(".{0,40}"),
        reason in arb_shortfall_reason(),
        depth in 0_usize..=16,
        uncertified in any::<bool>(),
    ) {
        let mut node = ShortfallNode::Atom {
            cap,
            param,
            reason,
            detail: "internal".to_owned(),
        };
        for level in 0..depth {
            node = match level % 3 {
                0 => ShortfallNode::AllOfFailed { children: vec![node] },
                1 => ShortfallNode::AnyOfNoneMatched { attempted: vec![node] },
                _ => ShortfallNode::PreferNoneMatched { attempted: vec![node] },
            };
        }
        let refusal = PreflightRefusal {
            world_id: "world-test".to_owned(),
            release_digest: "digest-test".to_owned(),
            client_platform: "shell-test".to_owned(),
            shortfall: Some(node),
            remediations: Vec::new(),
            unsupported_specializations: Vec::new(),
            scanned_uncertified: uncertified,
            scanned_exceeds_declared: BTreeSet::new(),
            scanned_not_granted: BTreeSet::new(),
        };
        let rendered = render_refusal(&refusal);
        prop_assert!(rendered.starts_with("Capability preflight blocked.\n"));
        prop_assert!(rendered.lines().count() <= 130);
        if depth >= 12 {
            prop_assert!(rendered.contains("- Additional details omitted.\n"));
        }
    }
}
