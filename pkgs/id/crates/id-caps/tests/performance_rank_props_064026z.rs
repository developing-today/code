//! Property-based tests for `id_caps::performance_rank` (Run 064026z).
//!
//! Covers `PerformanceRank` ordering and string/serde round-trips,
//! component-wise monotonicity and worst-dimension dominance of `classify`,
//! inclusive ceiling boundaries across all four dimensions, `shield_action`
//! and `shield_decision` trust-tier invariants, and `deny_unknown_fields`.

use id_caps::performance_rank::{
    PerformanceMeasurement, PerformanceRank, PetnameTrust, ShieldAction, classify, shield_action,
    shield_decision,
};
use proptest::prelude::*;

fn arb_dim_value() -> impl Strategy<Value = u64> {
    prop_oneof![
        Just(0u64),
        Just(100u64),
        Just(101u64),
        Just(400u64),
        Just(1_600u64),
        Just(6_400u64),
        Just(25_600u64),
        Just(10_000u64),
        Just(50_000u64),
        Just(200_000u64),
        Just(1_000_000u64),
        Just(5_000_000u64),
        Just(1u64 << 20),
        Just(8u64 << 20),
        Just(16u64 << 20),
        Just(32u64 << 20),
        Just(64u64 << 20),
        Just(128u64 << 20),
        Just(256u64 << 20),
        Just(512u64 << 20),
        Just(1u64 << 30),
        Just(4u64 << 30),
        Just(u64::MAX),
        any::<u64>(),
    ]
}

fn arb_measurement() -> impl Strategy<Value = PerformanceMeasurement> {
    (
        arb_dim_value(),
        arb_dim_value(),
        arb_dim_value(),
        arb_dim_value(),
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

proptest! {
    #[test]
    fn rank_ordering_display_and_enum_serde_roundtrips(
        rank in arb_rank(),
        trust in arb_trust(),
    ) {
        for pair in PerformanceRank::ALL.windows(2) {
            if let (Some(better), Some(worse)) = (pair.first(), pair.get(1)) {
                prop_assert!(better < worse);
            }
        }
        prop_assert_eq!(format!("{rank}"), rank.as_str());

        let rank_json = serde_json::to_string(&rank);
        prop_assert!(rank_json.is_ok());
        if let Ok(encoded) = rank_json {
            let decoded: Result<PerformanceRank, _> = serde_json::from_str(&encoded);
            prop_assert_eq!(decoded.ok(), Some(rank));
        }

        let trust_json = serde_json::to_string(&trust);
        prop_assert!(trust_json.is_ok());
        if let Ok(encoded) = trust_json {
            let decoded: Result<PetnameTrust, _> = serde_json::from_str(&encoded);
            prop_assert_eq!(decoded.ok(), Some(trust));
        }
    }

    #[test]
    fn classify_is_monotonic_and_worst_dimension_decides(
        a in arb_measurement(),
        d_mem in 0u64..=10_000_000,
        d_fuel in 0u64..=10_000_000,
        d_blob in 0u64..=10_000_000,
        d_media in 0u64..=50_000,
    ) {
        let b = PerformanceMeasurement {
            wasm_memory_bytes: a.wasm_memory_bytes.saturating_add(d_mem),
            per_tick_fuel: a.per_tick_fuel.saturating_add(d_fuel),
            blob_download_bytes: a.blob_download_bytes.saturating_add(d_blob),
            media_complexity: a.media_complexity.saturating_add(d_media),
        };
        prop_assert!(classify(&a) <= classify(&b));

        let zero = PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: 0,
            blob_download_bytes: 0,
            media_complexity: 0,
        };
        let worst = [
            classify(&PerformanceMeasurement {
                wasm_memory_bytes: a.wasm_memory_bytes,
                ..zero
            }),
            classify(&PerformanceMeasurement {
                per_tick_fuel: a.per_tick_fuel,
                ..zero
            }),
            classify(&PerformanceMeasurement {
                blob_download_bytes: a.blob_download_bytes,
                ..zero
            }),
            classify(&PerformanceMeasurement {
                media_complexity: a.media_complexity,
                ..zero
            }),
        ]
        .into_iter()
        .max()
        .unwrap_or(PerformanceRank::Excellent);

        prop_assert_eq!(classify(&a), worst);
    }

    #[test]
    fn ceiling_boundaries_are_inclusive_across_all_dimensions(
        tier_idx in 0usize..4,
    ) {
        let mem_ceilings = [16u64 << 20, 64 << 20, 256 << 20, 1 << 30];
        let fuel_ceilings = [10_000u64, 50_000, 200_000, 1_000_000];
        let blob_ceilings = [1u64 << 20, 8 << 20, 32 << 20, 128 << 20];
        let media_ceilings = [100u64, 400, 1_600, 6_400];

        let zero = PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: 0,
            blob_download_bytes: 0,
            media_complexity: 0,
        };

        if let (Some(&expected), Some(&next_worse)) = (
            PerformanceRank::ALL.get(tier_idx),
            PerformanceRank::ALL.get(tier_idx + 1),
        ) {
            if let Some(&c) = mem_ceilings.get(tier_idx) {
                prop_assert_eq!(
                    classify(&PerformanceMeasurement { wasm_memory_bytes: c, ..zero }),
                    expected
                );
                prop_assert_eq!(
                    classify(&PerformanceMeasurement { wasm_memory_bytes: c + 1, ..zero }),
                    next_worse
                );
            }
            if let Some(&c) = fuel_ceilings.get(tier_idx) {
                prop_assert_eq!(
                    classify(&PerformanceMeasurement { per_tick_fuel: c, ..zero }),
                    expected
                );
                prop_assert_eq!(
                    classify(&PerformanceMeasurement { per_tick_fuel: c + 1, ..zero }),
                    next_worse
                );
            }
            if let Some(&c) = blob_ceilings.get(tier_idx) {
                prop_assert_eq!(
                    classify(&PerformanceMeasurement { blob_download_bytes: c, ..zero }),
                    expected
                );
                prop_assert_eq!(
                    classify(&PerformanceMeasurement { blob_download_bytes: c + 1, ..zero }),
                    next_worse
                );
            }
            if let Some(&c) = media_ceilings.get(tier_idx) {
                prop_assert_eq!(
                    classify(&PerformanceMeasurement { media_complexity: c, ..zero }),
                    expected
                );
                prop_assert_eq!(
                    classify(&PerformanceMeasurement { media_complexity: c + 1, ..zero }),
                    next_worse
                );
            }
        }
    }

    #[test]
    fn shield_action_and_decision_match_trust_table(
        measurement in arb_measurement(),
        minimum in arb_rank(),
        trust in arb_trust(),
    ) {
        let rank = classify(&measurement);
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

        let decision = shield_decision(&measurement, minimum, trust);
        prop_assert_eq!(decision.rank, rank);
        prop_assert_eq!(decision.minimum, minimum);
        prop_assert_eq!(decision.trust, trust);
        prop_assert_eq!(decision.action, action);

        let action_json = serde_json::to_string(&action);
        prop_assert!(action_json.is_ok());
        if let Ok(encoded) = action_json {
            let decoded: Result<ShieldAction, _> = serde_json::from_str(&encoded);
            prop_assert_eq!(decoded.ok(), Some(action));
        }
    }

    #[test]
    fn measurement_json_roundtrips_and_rejects_unknown_fields(
        measurement in arb_measurement(),
        extra_key in "[a-z][a-z0-9_]{1,12}",
    ) {
        let encoded = serde_json::to_string(&measurement);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<PerformanceMeasurement, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(measurement));
        }

        let known = [
            "wasm_memory_bytes",
            "per_tick_fuel",
            "blob_download_bytes",
            "media_complexity",
        ];
        if !known.contains(&extra_key.as_str()) {
            let val_res = serde_json::to_value(measurement);
            prop_assert!(val_res.is_ok());
            if let Ok(mut val) = val_res
                && let Some(obj) = val.as_object_mut()
            {
                obj.insert(extra_key, serde_json::json!(true));
                prop_assert!(serde_json::from_value::<PerformanceMeasurement>(val).is_err());
            }
        }
    }
}
