//! Contract and property tests for `id_caps::performance_rank` (`WANTS_PROTOCOL.md` drift audit).
//!
//! Pins the public contract of [`PerformanceMeasurement`], [`PerformanceRank`],
//! [`PetnameTrust`], [`ShieldAction`], [`ShieldDecision`], [`classify`],
//! [`shield_action`], and [`shield_decision`]:
//! - `PerformanceRank::ALL` total order (`Excellent < Good < Medium < Poor < VeryPoor`),
//!   exact `as_str()` / `Display` / `serde_json` snake_case parity, and unknown-tag rejection.
//! - Inclusive upper-bound ceilings across all four dimensions (`wasm_memory_bytes`,
//!   `per_tick_fuel`, `blob_download_bytes`, `media_complexity`) at every boundary `c` and `c + 1`,
//!   plus zero and `u64::MAX` extremes.
//! - Worst-dimension dominance and componentwise monotonicity of [`classify`].
//! - Complete 5 × 5 × 4 = 100-entry truth table of [`shield_action`] and [`PetnameTrust`] /
//!   [`ShieldAction`] snake_case JSON wire representations.
//! - [`shield_decision`] exact input echoing and consistency with `classify` + `shield_action`.

use id_caps::performance_rank::{
    PerformanceMeasurement, PerformanceRank, PetnameTrust, ShieldAction, ShieldDecision, classify,
    shield_action, shield_decision,
};
use proptest::prelude::*;

const ZERO: PerformanceMeasurement = PerformanceMeasurement {
    wasm_memory_bytes: 0,
    per_tick_fuel: 0,
    blob_download_bytes: 0,
    media_complexity: 0,
};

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

#[test]
fn performance_rank_order_display_and_serde_are_canonical() {
    let expected = [
        (PerformanceRank::Excellent, "excellent"),
        (PerformanceRank::Good, "good"),
        (PerformanceRank::Medium, "medium"),
        (PerformanceRank::Poor, "poor"),
        (PerformanceRank::VeryPoor, "very_poor"),
    ];

    assert_eq!(PerformanceRank::ALL.len(), expected.len());
    for (idx, (rank, wire)) in expected.iter().enumerate() {
        assert_eq!(PerformanceRank::ALL[idx], *rank);
        assert_eq!(rank.as_str(), *wire);
        assert_eq!(rank.to_string(), *wire);

        let serialized = serde_json::to_string(rank);
        assert!(serialized.is_ok());
        if let Ok(json) = serialized {
            assert_eq!(json, format!("\"{wire}\""));
            let roundtrip: Result<PerformanceRank, _> = serde_json::from_str(&json);
            assert_eq!(roundtrip.ok(), Some(*rank));
        }
    }

    for pair in PerformanceRank::ALL.windows(2) {
        assert!(pair[0] < pair[1]);
    }

    let invalid: Result<PerformanceRank, _> = serde_json::from_str("\"ultra\"");
    assert!(invalid.is_err());
}

#[test]
fn petname_trust_and_shield_action_serde_and_order_are_canonical() {
    let trust_cases = [
        (PetnameTrust::Trusted, "trusted"),
        (PetnameTrust::Known, "known"),
        (PetnameTrust::Stranger, "stranger"),
        (PetnameTrust::Untrusted, "untrusted"),
    ];
    for pair in ALL_TRUSTS.windows(2) {
        assert!(pair[0] < pair[1]);
    }
    for (trust, wire) in trust_cases {
        let serialized = serde_json::to_string(&trust);
        assert!(serialized.is_ok());
        if let Ok(json) = serialized {
            assert_eq!(json, format!("\"{wire}\""));
            let roundtrip: Result<PetnameTrust, _> = serde_json::from_str(&json);
            assert_eq!(roundtrip.ok(), Some(trust));
        }
    }

    let action_cases = [
        (ShieldAction::Show, "show"),
        (ShieldAction::Degrade, "degrade"),
        (ShieldAction::SubstituteFallback, "substitute_fallback"),
        (ShieldAction::Block, "block"),
    ];
    for (action, wire) in action_cases {
        let serialized = serde_json::to_string(&action);
        assert!(serialized.is_ok());
        if let Ok(json) = serialized {
            assert_eq!(json, format!("\"{wire}\""));
            let roundtrip: Result<ShieldAction, _> = serde_json::from_str(&json);
            assert_eq!(roundtrip.ok(), Some(action));
        }
    }
}

#[test]
fn all_four_dimension_ceiling_boundaries_are_inclusive() {
    assert_eq!(classify(&ZERO), PerformanceRank::Excellent);

    let wasm_ceilings = [16_u64 << 20, 64 << 20, 256 << 20, 1 << 30, 4 << 30];
    let fuel_ceilings = [10_000_u64, 50_000, 200_000, 1_000_000, 5_000_000];
    let blob_ceilings = [1_u64 << 20, 8 << 20, 32 << 20, 128 << 20, 512 << 20];
    let media_ceilings = [100_u64, 400, 1_600, 6_400, 25_600];

    for idx in 0..PerformanceRank::ALL.len() {
        let rank = PerformanceRank::ALL[idx];
        let next_rank = if idx + 1 < PerformanceRank::ALL.len() {
            PerformanceRank::ALL[idx + 1]
        } else {
            PerformanceRank::VeryPoor
        };

        assert_eq!(
            classify(&PerformanceMeasurement {
                wasm_memory_bytes: wasm_ceilings[idx],
                ..ZERO
            }),
            rank
        );
        assert_eq!(
            classify(&PerformanceMeasurement {
                wasm_memory_bytes: wasm_ceilings[idx] + 1,
                ..ZERO
            }),
            next_rank
        );

        assert_eq!(
            classify(&PerformanceMeasurement {
                per_tick_fuel: fuel_ceilings[idx],
                ..ZERO
            }),
            rank
        );
        assert_eq!(
            classify(&PerformanceMeasurement {
                per_tick_fuel: fuel_ceilings[idx] + 1,
                ..ZERO
            }),
            next_rank
        );

        assert_eq!(
            classify(&PerformanceMeasurement {
                blob_download_bytes: blob_ceilings[idx],
                ..ZERO
            }),
            rank
        );
        assert_eq!(
            classify(&PerformanceMeasurement {
                blob_download_bytes: blob_ceilings[idx] + 1,
                ..ZERO
            }),
            next_rank
        );

        assert_eq!(
            classify(&PerformanceMeasurement {
                media_complexity: media_ceilings[idx],
                ..ZERO
            }),
            rank
        );
        assert_eq!(
            classify(&PerformanceMeasurement {
                media_complexity: media_ceilings[idx] + 1,
                ..ZERO
            }),
            next_rank
        );
    }

    let max_measurement = PerformanceMeasurement {
        wasm_memory_bytes: u64::MAX,
        per_tick_fuel: u64::MAX,
        blob_download_bytes: u64::MAX,
        media_complexity: u64::MAX,
    };
    assert_eq!(classify(&max_measurement), PerformanceRank::VeryPoor);
}

#[test]
fn shield_action_exhaustive_100_entry_truth_table() {
    for rank in PerformanceRank::ALL {
        for minimum in PerformanceRank::ALL {
            for trust in ALL_TRUSTS {
                let expected = if rank <= minimum {
                    ShieldAction::Show
                } else {
                    match trust {
                        PetnameTrust::Trusted => ShieldAction::Degrade,
                        PetnameTrust::Known => ShieldAction::SubstituteFallback,
                        PetnameTrust::Stranger | PetnameTrust::Untrusted => ShieldAction::Block,
                    }
                };
                assert_eq!(shield_action(rank, minimum, trust), expected);
            }
        }
    }
}

proptest! {
    #[test]
    fn classify_equals_worst_single_dimension(m in arb_measurement()) {
        let r_mem = classify(&PerformanceMeasurement { wasm_memory_bytes: m.wasm_memory_bytes, ..ZERO });
        let r_fuel = classify(&PerformanceMeasurement { per_tick_fuel: m.per_tick_fuel, ..ZERO });
        let r_blob = classify(&PerformanceMeasurement { blob_download_bytes: m.blob_download_bytes, ..ZERO });
        let r_media = classify(&PerformanceMeasurement { media_complexity: m.media_complexity, ..ZERO });
        let worst = r_mem.max(r_fuel).max(r_blob).max(r_media);
        prop_assert_eq!(classify(&m), worst);
    }

    #[test]
    fn classify_is_monotone_in_every_dimension(
        a in arb_measurement(),
        d_mem in 0_u64..1_000_000_000_u64,
        d_fuel in 0_u64..1_000_000_u64,
        d_blob in 0_u64..1_000_000_000_u64,
        d_media in 0_u64..100_000_u64,
    ) {
        let b = PerformanceMeasurement {
            wasm_memory_bytes: a.wasm_memory_bytes.saturating_add(d_mem),
            per_tick_fuel: a.per_tick_fuel.saturating_add(d_fuel),
            blob_download_bytes: a.blob_download_bytes.saturating_add(d_blob),
            media_complexity: a.media_complexity.saturating_add(d_media),
        };
        prop_assert!(classify(&b) >= classify(&a));
    }

    #[test]
    fn measurement_json_roundtrip_is_lossless(m in arb_measurement()) {
        let encoded = serde_json::to_string(&m);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<PerformanceMeasurement, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(m));
        }
    }

    #[test]
    fn shield_decision_matches_classify_and_shield_action(
        m in arb_measurement(),
        minimum in arb_rank(),
        trust in arb_trust(),
    ) {
        let decision = shield_decision(&m, minimum, trust);
        let expected_rank = classify(&m);
        let expected = ShieldDecision {
            rank: expected_rank,
            minimum,
            trust,
            action: shield_action(expected_rank, minimum, trust),
        };
        prop_assert_eq!(decision, expected);
    }
}
