//! Property-based tests for `cap_class` and `performance_rank` invariants.
//!
//! Run `085302z` (`Refs #4403`, `Refs #25105`).

use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CAP_CLASSES, CLASS_NONE, CLASS_UNKNOWN, UNKNOWN_CAP_CLASS, cap_class,
    is_known_cap_class, resolve_cap_class,
};
use id_caps::performance_rank::{
    PerformanceMeasurement, PerformanceRank, PetnameTrust, ShieldAction, classify, shield_action,
    shield_decision,
};
use proptest::prelude::*;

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

proptest! {
    #[test]
    fn cap_class_table_resolution_and_unknown_fallback(
        idx in 0usize..128,
        unknown_suffix in "[a-z0-9_]{1,16}",
    ) {
        prop_assert!(CAP_CLASS_TABLE_VERSION >= 1);
        prop_assert!(!CAP_CLASSES.is_empty());

        let entry = &CAP_CLASSES[idx % CAP_CLASSES.len()];
        prop_assert_eq!(cap_class(entry.id), Some(entry));
        prop_assert_eq!(resolve_cap_class(entry.id), entry);
        prop_assert!(is_known_cap_class(entry.id));
        prop_assert_eq!(entry.disclosing(), entry.message.is_some());

        let none_class = resolve_cap_class(CLASS_NONE);
        prop_assert!(none_class.is_none());
        prop_assert!(!none_class.disclosing());
        prop_assert!(!none_class.is_unknown());

        prop_assert!(UNKNOWN_CAP_CLASS.is_unknown());
        prop_assert!(UNKNOWN_CAP_CLASS.disclosing());
        prop_assert_eq!(UNKNOWN_CAP_CLASS.id, CLASS_UNKNOWN);

        let synthetic = format!("nonexistent.class.{unknown_suffix}");
        prop_assert_eq!(cap_class(&synthetic), None);
        prop_assert!(!is_known_cap_class(&synthetic));
        prop_assert_eq!(resolve_cap_class(&synthetic), &UNKNOWN_CAP_CLASS);
    }

    #[test]
    fn performance_rank_monotonic_and_worst_dimension_dominates(
        mem in 0u64..(8u64 << 30),
        fuel in 0u64..10_000_000,
        dl in 0u64..(1u64 << 30),
        media in 0u64..50_000,
        mem_delta in 0u64..(1u64 << 30),
        fuel_delta in 0u64..1_000_000,
        dl_delta in 0u64..(128u64 << 20),
        media_delta in 0u64..10_000,
    ) {
        let base = PerformanceMeasurement {
            wasm_memory_bytes: mem,
            per_tick_fuel: fuel,
            blob_download_bytes: dl,
            media_complexity: media,
        };
        let bumped = PerformanceMeasurement {
            wasm_memory_bytes: mem.saturating_add(mem_delta),
            per_tick_fuel: fuel.saturating_add(fuel_delta),
            blob_download_bytes: dl.saturating_add(dl_delta),
            media_complexity: media.saturating_add(media_delta),
        };

        let r_base = classify(&base);
        let r_bumped = classify(&bumped);
        prop_assert!(r_base <= r_bumped);

        // Each single-axis measurement must be <= the combined measurement's rank.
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
        let r_dl = classify(&PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: 0,
            blob_download_bytes: dl,
            media_complexity: 0,
        });
        let r_media = classify(&PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: 0,
            blob_download_bytes: 0,
            media_complexity: media,
        });
        let max_axis = r_mem.max(r_fuel).max(r_dl).max(r_media);
        prop_assert_eq!(r_base, max_axis);

        prop_assert_eq!(format!("{r_base}"), r_base.as_str());
        prop_assert!(PerformanceRank::ALL.contains(&r_base));
    }

    #[test]
    fn shield_action_and_decision_respect_minimum_and_trust_tiers(
        mem in 0u64..(6u64 << 30),
        fuel in 0u64..8_000_000,
        dl in 0u64..(700u64 << 20),
        media in 0u64..40_000,
        minimum in rank_strategy(),
        trust in trust_strategy(),
    ) {
        let measurement = PerformanceMeasurement {
            wasm_memory_bytes: mem,
            per_tick_fuel: fuel,
            blob_download_bytes: dl,
            media_complexity: media,
        };
        let rank = classify(&measurement);
        let action = shield_action(rank, minimum, trust);
        let decision = shield_decision(&measurement, minimum, trust);

        prop_assert_eq!(decision.rank, rank);
        prop_assert_eq!(decision.minimum, minimum);
        prop_assert_eq!(decision.trust, trust);
        prop_assert_eq!(decision.action, action);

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
    }
}
