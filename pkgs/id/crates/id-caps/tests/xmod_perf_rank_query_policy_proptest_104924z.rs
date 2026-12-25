//! Cross-module property-based tests for `performance_rank` and `query_policy`
//! (#4403, #25105).
//!
//! Covers:
//! - `performance_rank::classify` monotonicity and worst-dimension dominance
//! - `performance_rank::shield_action` and `shield_decision` minimum-rank and trust-tier table
//! - `query_policy::ClassifiedQueryContext` S2 default and remote S3 prohibition
//! - `query_policy::ClassifiedGraphPolicy` deny-wins composition, `LowDisclosure`, and
//!   order-independent `authority_generation` sensitivity
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeSet, HashMap};

use id_caps::performance_rank::{
    PerformanceMeasurement, PerformanceRank, PetnameTrust, ShieldAction, classify, shield_action,
    shield_decision,
};
use id_caps::query_policy::{
    ClassifiedGraphPolicy, ClassifiedQueryContext, QueryOrigin, QuerySensitivity,
};
use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

const ALL_TRUSTS: [PetnameTrust; 4] = [
    PetnameTrust::Trusted,
    PetnameTrust::Known,
    PetnameTrust::Stranger,
    PetnameTrust::Untrusted,
];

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

fn arb_sensitivity() -> impl Strategy<Value = QuerySensitivity> {
    prop_oneof![
        Just(QuerySensitivity::S0),
        Just(QuerySensitivity::S1),
        Just(QuerySensitivity::S2),
        Just(QuerySensitivity::S3),
    ]
}

fn arb_origin() -> impl Strategy<Value = QueryOrigin> {
    prop_oneof![Just(QueryOrigin::Local), Just(QueryOrigin::Remote)]
}

struct StubAuthority {
    allow: bool,
    generation: u64,
}

impl GraphReadPolicy for StubAuthority {
    fn may_read(&self, _graph: &LogicalGraphId) -> bool {
        self.allow
    }

    fn authority_generation(&self) -> u64 {
        self.generation
    }
}

fn graph_id(byte: u8) -> LogicalGraphId {
    LogicalGraphId::new([byte; 32])
}

proptest! {
    #[test]
    fn prop_performance_rank_monotone_and_worst_dimension_dominates(
        mem in 0u64..=(6u64 << 30),
        fuel in 0u64..=8_000_000u64,
        blob in 0u64..=(700u64 << 20),
        media in 0u64..=40_000u64,
        d_mem in 0u64..=(1u64 << 30),
        d_fuel in 0u64..=500_000u64,
        d_blob in 0u64..=(64u64 << 20),
        d_media in 0u64..=5_000u64,
    ) {
        let base = PerformanceMeasurement {
            wasm_memory_bytes: mem,
            per_tick_fuel: fuel,
            blob_download_bytes: blob,
            media_complexity: media,
        };
        let heavier = PerformanceMeasurement {
            wasm_memory_bytes: mem.saturating_add(d_mem),
            per_tick_fuel: fuel.saturating_add(d_fuel),
            blob_download_bytes: blob.saturating_add(d_blob),
            media_complexity: media.saturating_add(d_media),
        };

        let base_rank = classify(&base);
        let heavier_rank = classify(&heavier);
        prop_assert!(heavier_rank >= base_rank);

        let r_mem = classify(&PerformanceMeasurement {
            wasm_memory_bytes: mem,
            per_tick_fuel: 0,
            blob_download_bytes: 0,
            media_complexity: 0,
        });
        let r_fuel = classify(&PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: fuel,
            blob_download_bytes: 0,
            media_complexity: 0,
        });
        let r_blob = classify(&PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: 0,
            blob_download_bytes: blob,
            media_complexity: 0,
        });
        let r_media = classify(&PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: 0,
            blob_download_bytes: 0,
            media_complexity: media,
        });
        let worst = [r_mem, r_fuel, r_blob, r_media].into_iter().max().unwrap();
        prop_assert_eq!(base_rank, worst);
        prop_assert_eq!(base_rank.to_string(), base_rank.as_str());

        let labels: BTreeSet<&str> = PerformanceRank::ALL.iter().map(|r| r.as_str()).collect();
        prop_assert_eq!(labels.len(), PerformanceRank::ALL.len());
    }

    #[test]
    fn prop_shield_decision_matches_minimum_and_trust_table(
        mem in 0u64..=(6u64 << 30),
        fuel in 0u64..=8_000_000u64,
        blob in 0u64..=(700u64 << 20),
        media in 0u64..=40_000u64,
        minimum in arb_rank(),
        trust in arb_trust(),
    ) {
        let measurement = PerformanceMeasurement {
            wasm_memory_bytes: mem,
            per_tick_fuel: fuel,
            blob_download_bytes: blob,
            media_complexity: media,
        };
        let decision = shield_decision(&measurement, minimum, trust);
        let expected_rank = classify(&measurement);
        prop_assert_eq!(decision.rank, expected_rank);
        prop_assert_eq!(decision.minimum, minimum);
        prop_assert_eq!(decision.trust, trust);
        prop_assert_eq!(decision.action, shield_action(expected_rank, minimum, trust));

        if expected_rank <= minimum {
            for t in ALL_TRUSTS {
                prop_assert_eq!(shield_action(expected_rank, minimum, t), ShieldAction::Show);
            }
        } else {
            let expected_action = match trust {
                PetnameTrust::Trusted => ShieldAction::Degrade,
                PetnameTrust::Known => ShieldAction::SubstituteFallback,
                PetnameTrust::Stranger | PetnameTrust::Untrusted => ShieldAction::Block,
            };
            prop_assert_eq!(decision.action, expected_action);
        }
    }

    #[test]
    fn prop_classified_query_context_defaults_and_remote_s3_block(
        labeled_byte in 1u8..=100u8,
        unlabeled_byte in 101u8..=200u8,
        labeled_sens in arb_sensitivity(),
        clearance in arb_sensitivity(),
        origin in arb_origin(),
    ) {
        let g_labeled = graph_id(labeled_byte);
        let g_unlabeled = graph_id(unlabeled_byte);
        let mut classifications = HashMap::new();
        classifications.insert(g_labeled, labeled_sens);

        let ctx = ClassifiedQueryContext::new(&classifications, clearance, origin);
        prop_assert_eq!(ctx.clearance(), clearance);
        prop_assert_eq!(ctx.origin(), origin);
        prop_assert_eq!(ctx.effective_sensitivity(&g_labeled), labeled_sens);
        prop_assert_eq!(ctx.effective_sensitivity(&g_unlabeled), QuerySensitivity::S2);

        prop_assert_eq!(labeled_sens.is_public(), labeled_sens == QuerySensitivity::S0);
        prop_assert_eq!(labeled_sens.is_restricted(), labeled_sens == QuerySensitivity::S3);
        prop_assert_eq!(origin.is_local(), origin == QueryOrigin::Local);
        prop_assert_eq!(origin.is_remote(), origin == QueryOrigin::Remote);

        let expect_labeled =
            labeled_sens <= clearance && !(labeled_sens.is_restricted() && origin.is_remote());
        prop_assert_eq!(ctx.permits_classification(&g_labeled), expect_labeled);

        let expect_unlabeled = QuerySensitivity::S2 <= clearance;
        prop_assert_eq!(ctx.permits_classification(&g_unlabeled), expect_unlabeled);
    }

    #[test]
    fn prop_classified_graph_policy_deny_wins_and_order_independent_gen(
        g1_byte in 1u8..=50u8,
        g2_byte in 51u8..=100u8,
        s1 in arb_sensitivity(),
        s2 in arb_sensitivity(),
        clearance in arb_sensitivity(),
        origin in arb_origin(),
        allow in any::<bool>(),
        auth_gen in any::<u64>(),
    ) {
        let g1 = graph_id(g1_byte);
        let g2 = graph_id(g2_byte);

        let mut map_ab = HashMap::new();
        map_ab.insert(g1, s1);
        map_ab.insert(g2, s2);

        let mut map_ba = HashMap::new();
        map_ba.insert(g2, s2);
        map_ba.insert(g1, s1);

        let auth = StubAuthority {
            allow,
            generation: auth_gen,
        };
        let policy_ab = ClassifiedGraphPolicy {
            authority: &auth,
            classifications: &map_ab,
            clearance,
            origin,
        };
        let policy_ba = ClassifiedGraphPolicy {
            authority: &auth,
            classifications: &map_ba,
            clearance,
            origin,
        };

        prop_assert_eq!(policy_ab.disclosure_profile(), DisclosureProfile::LowDisclosure);
        prop_assert_eq!(policy_ab.authority_generation(), policy_ba.authority_generation());

        let ctx = ClassifiedQueryContext::new(&map_ab, clearance, origin);
        prop_assert_eq!(policy_ab.may_read(&g1), allow && ctx.permits_classification(&g1));
        prop_assert_eq!(policy_ab.may_read(&g2), allow && ctx.permits_classification(&g2));

        // Flipping origin must perturb the derived authority generation.
        let flipped_origin = match origin {
            QueryOrigin::Local => QueryOrigin::Remote,
            QueryOrigin::Remote => QueryOrigin::Local,
        };
        let policy_flipped = ClassifiedGraphPolicy {
            authority: &auth,
            classifications: &map_ab,
            clearance,
            origin: flipped_origin,
        };
        prop_assert_ne!(
            policy_ab.authority_generation(),
            policy_flipped.authority_generation()
        );
    }
}
