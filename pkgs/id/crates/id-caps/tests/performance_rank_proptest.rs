#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_caps::performance_rank` (#21481, #20785, #4403).

use proptest::prelude::*;

use id_caps::performance_rank::{
    PerformanceMeasurement, PerformanceRank, PetnameTrust, ShieldAction, classify, shield_action,
    shield_decision,
};

const WASM_CEILINGS: [u64; 5] = [16 << 20, 64 << 20, 256 << 20, 1 << 30, 4 << 30];
const FUEL_CEILINGS: [u64; 5] = [10_000, 50_000, 200_000, 1_000_000, 5_000_000];
const BLOB_CEILINGS: [u64; 5] = [1 << 20, 8 << 20, 32 << 20, 128 << 20, 512 << 20];
const MEDIA_CEILINGS: [u64; 5] = [100, 400, 1_600, 6_400, 25_600];

fn oracle_dim_rank(value: u64, ceilings: [u64; 5]) -> PerformanceRank {
    if value <= ceilings[0] {
        PerformanceRank::Excellent
    } else if value <= ceilings[1] {
        PerformanceRank::Good
    } else if value <= ceilings[2] {
        PerformanceRank::Medium
    } else if value <= ceilings[3] {
        PerformanceRank::Poor
    } else {
        PerformanceRank::VeryPoor
    }
}

fn boundary_u64(ceilings: [u64; 5]) -> impl Strategy<Value = u64> {
    prop_oneof![
        Just(0u64),
        Just(ceilings[0]),
        Just(ceilings[0] + 1),
        Just(ceilings[1]),
        Just(ceilings[1] + 1),
        Just(ceilings[2]),
        Just(ceilings[2] + 1),
        Just(ceilings[3]),
        Just(ceilings[3] + 1),
        Just(ceilings[4]),
        Just(ceilings[4] + 1),
        Just(u64::MAX),
        any::<u64>(),
    ]
}

fn measurement_strategy() -> impl Strategy<Value = PerformanceMeasurement> {
    (
        boundary_u64(WASM_CEILINGS),
        boundary_u64(FUEL_CEILINGS),
        boundary_u64(BLOB_CEILINGS),
        boundary_u64(MEDIA_CEILINGS),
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

fn rank_strategy() -> impl Strategy<Value = PerformanceRank> {
    prop_oneof![
        Just(PerformanceRank::Excellent),
        Just(PerformanceRank::Good),
        Just(PerformanceRank::Medium),
        Just(PerformanceRank::Poor),
        Just(PerformanceRank::VeryPoor),
    ]
}

fn trust_strategy() -> impl Strategy<Value = PetnameTrust> {
    prop_oneof![
        Just(PetnameTrust::Trusted),
        Just(PetnameTrust::Known),
        Just(PetnameTrust::Stranger),
        Just(PetnameTrust::Untrusted),
    ]
}

fn action_severity(action: ShieldAction) -> u8 {
    match action {
        ShieldAction::Show => 0,
        ShieldAction::Degrade => 1,
        ShieldAction::SubstituteFallback => 2,
        ShieldAction::Block => 3,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// `classify` matches the exact 4-dimension inclusive ceiling oracle across
    /// all boundaries up to `u64::MAX`, and equals the worst single-dimension rank.
    #[test]
    fn classify_matches_ceiling_oracle_and_worst_dimension(m in measurement_strategy()) {
        let r_wasm = oracle_dim_rank(m.wasm_memory_bytes, WASM_CEILINGS);
        let r_fuel = oracle_dim_rank(m.per_tick_fuel, FUEL_CEILINGS);
        let r_blob = oracle_dim_rank(m.blob_download_bytes, BLOB_CEILINGS);
        let r_media = oracle_dim_rank(m.media_complexity, MEDIA_CEILINGS);

        let expected = r_wasm.max(r_fuel).max(r_blob).max(r_media);
        prop_assert_eq!(classify(&m), expected);

        // Single-dimension projections must agree with the oracle and never exceed full rank.
        let only_wasm = PerformanceMeasurement {
            wasm_memory_bytes: m.wasm_memory_bytes,
            per_tick_fuel: 0,
            blob_download_bytes: 0,
            media_complexity: 0,
        };
        let only_fuel = PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: m.per_tick_fuel,
            blob_download_bytes: 0,
            media_complexity: 0,
        };
        let only_blob = PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: 0,
            blob_download_bytes: m.blob_download_bytes,
            media_complexity: 0,
        };
        let only_media = PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: 0,
            blob_download_bytes: 0,
            media_complexity: m.media_complexity,
        };
        prop_assert_eq!(classify(&only_wasm), r_wasm);
        prop_assert_eq!(classify(&only_fuel), r_fuel);
        prop_assert_eq!(classify(&only_blob), r_blob);
        prop_assert_eq!(classify(&only_media), r_media);
    }

    /// `classify` is a join-semilattice homomorphism: pointwise max of two
    /// measurements classifies to the max (heavier) of their individual ranks,
    /// and increasing any dimension never improves the rank.
    #[test]
    fn classify_is_monotone_join_homomorphism(
        a in measurement_strategy(),
        b in measurement_strategy(),
    ) {
        let joined = PerformanceMeasurement {
            wasm_memory_bytes: a.wasm_memory_bytes.max(b.wasm_memory_bytes),
            per_tick_fuel: a.per_tick_fuel.max(b.per_tick_fuel),
            blob_download_bytes: a.blob_download_bytes.max(b.blob_download_bytes),
            media_complexity: a.media_complexity.max(b.media_complexity),
        };
        let ra = classify(&a);
        let rb = classify(&b);
        let rj = classify(&joined);
        prop_assert_eq!(rj, ra.max(rb));
        prop_assert!(rj >= ra);
        prop_assert!(rj >= rb);
    }

    /// `shield_action` and `shield_decision` enforce the trust-tiered shield table,
    /// never bend the minimum line, and are monotone in both rank and trust severity.
    #[test]
    fn shield_table_and_monotonicity_invariants(
        m in measurement_strategy(),
        minimum in rank_strategy(),
        trust in trust_strategy(),
    ) {
        let decision = shield_decision(&m, minimum, trust);
        let rank = classify(&m);
        prop_assert_eq!(decision.rank, rank);
        prop_assert_eq!(decision.minimum, minimum);
        prop_assert_eq!(decision.trust, trust);
        prop_assert_eq!(decision.action, shield_action(rank, minimum, trust));

        if rank <= minimum {
            prop_assert_eq!(decision.action, ShieldAction::Show);
        } else {
            let expected = match trust {
                PetnameTrust::Trusted => ShieldAction::Degrade,
                PetnameTrust::Known => ShieldAction::SubstituteFallback,
                PetnameTrust::Stranger | PetnameTrust::Untrusted => ShieldAction::Block,
            };
            prop_assert_eq!(decision.action, expected);
        }

        // Decreasing trust never yields a more permissive shield action.
        let ordered_trust = [
            PetnameTrust::Trusted,
            PetnameTrust::Known,
            PetnameTrust::Stranger,
            PetnameTrust::Untrusted,
        ];
        for pair in ordered_trust.windows(2) {
            let more_trusted = action_severity(shield_action(rank, minimum, pair[0]));
            let less_trusted = action_severity(shield_action(rank, minimum, pair[1]));
            prop_assert!(more_trusted <= less_trusted);
        }
    }

    /// All public wire types round-trip through JSON, and `PerformanceRank::ALL`
    /// is strictly ascending with `Display == as_str()`.
    #[test]
    fn wire_types_json_roundtrip_and_rank_display(
        m in measurement_strategy(),
        rank in rank_strategy(),
        trust in trust_strategy(),
    ) {
        for pair in PerformanceRank::ALL.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }
        prop_assert_eq!(rank.to_string(), rank.as_str());

        let m_rt: PerformanceMeasurement =
            serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
        prop_assert_eq!(m_rt, m);

        let r_rt: PerformanceRank =
            serde_json::from_str(&serde_json::to_string(&rank).unwrap()).unwrap();
        prop_assert_eq!(r_rt, rank);

        let t_rt: PetnameTrust =
            serde_json::from_str(&serde_json::to_string(&trust).unwrap()).unwrap();
        prop_assert_eq!(t_rt, trust);

        let action = shield_action(rank, PerformanceRank::Medium, trust);
        let a_rt: ShieldAction =
            serde_json::from_str(&serde_json::to_string(&action).unwrap()).unwrap();
        prop_assert_eq!(a_rt, action);
    }
}
