//! Cross-module property-based tests for `world_limits` × `world_powers` × `preflight_text`.
//!
//! Run telemetry:
//! - Active model: Gemini (runtime exposes only generic name `Gemini`)
//! - Run UTC: 2026-12-24T06:05:36Z
//! - Run America/Chicago: 2026-12-24T00:05:36-06:00
//! - Seed: Gemini|2026-12-24T06:05:36Z|2026-12-24T00:05:36-06:00

use id_caps::world_limits::{
    DEFAULT_WORLD_TOTAL_MEMORY_BYTES, JOURNAL_ENTRY_OVERHEAD_BYTES, MAX_WORLD_MODULE_BYTES,
    WORLD_MEMORY_BASE_BYTES, WorldMemoryBudget, journal_entry_charge,
};
use id_caps::world_powers::{MUTED_TAG, WorldPowers, power_to_change_tag};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

proptest! {
    #[test]
    fn world_memory_budget_charge_release_and_high_water_invariants(
        limit in 100u64..=10_000u64,
        charges in proptest::collection::vec(0u64..=4_000u64, 1..20),
        releases in proptest::collection::vec(0u64..=4_000u64, 1..20),
    ) {
        let mut budget = WorldMemoryBudget::new(limit);
        prop_assert_eq!(budget.limit_bytes(), limit);
        prop_assert_eq!(budget.charged_bytes(), 0);
        prop_assert_eq!(budget.high_water_bytes(), 0);
        prop_assert_eq!(budget.refusal_count(), 0);

        let mut expected_refusals = 0u64;
        for (c, r) in charges.into_iter().zip(releases.into_iter()) {
            let before = budget.charged_bytes();
            let res = budget.try_charge(c);
            match before.checked_add(c) {
                Some(total) if total <= limit => {
                    prop_assert!(res.is_ok());
                    prop_assert_eq!(budget.charged_bytes(), total);
                    prop_assert!(budget.high_water_bytes() >= total);
                }
                _ => {
                    prop_assert!(res.is_err());
                    expected_refusals += 1;
                    prop_assert_eq!(budget.charged_bytes(), before);
                }
            }
            prop_assert_eq!(budget.refusal_count(), expected_refusals);
            prop_assert!(budget.charged_bytes() <= budget.high_water_bytes());
            prop_assert!(budget.high_water_bytes() <= limit);

            let prev = budget.charged_bytes();
            budget.release(r);
            prop_assert_eq!(budget.charged_bytes(), prev.saturating_sub(r));
        }
    }

    #[test]
    fn world_powers_bit_lattice_and_name_round_trip(
        raw_a in 0u16..=0x03ffu16,
        raw_b in 0u16..=0x03ffu16,
        tag in "[a-z0-9_-]{1,16}",
    ) {
        let mask = WorldPowers::all_recognized().bits();
        if (raw_a & !mask) != 0 {
            prop_assert_eq!(WorldPowers::from_bits(raw_a), None);
        }
        if let (Some(pa), Some(pb)) = (
            WorldPowers::from_bits(raw_a & mask),
            WorldPowers::from_bits(raw_b & mask),
        ) {
            prop_assert_eq!(pa.union(pb), pb.union(pa));
            prop_assert_eq!(pa.intersect(pb), pb.intersect(pa));
            prop_assert!(pa.union(pb).contains(pa));
            prop_assert!(pa.contains(pa.intersect(pb)));

            let names: Vec<&str> = pa.names().collect();
            prop_assert_eq!(WorldPowers::from_names(names), Some(pa));

            let eff = WorldPowers::effective(WorldScopes::EMPTY, pa);
            prop_assert!(eff.contains(pa));
        }

        if tag == MUTED_TAG {
            prop_assert_eq!(power_to_change_tag(&tag), WorldPowers::MUTE);
        } else {
            prop_assert_eq!(power_to_change_tag(&tag), WorldPowers::TAG);
        }
    }

    #[test]
    fn journal_entry_charge_is_monotone_and_includes_overhead(a in 0usize..=100_000, b in 0usize..=100_000) {
        let ca = journal_entry_charge(a);
        let cb = journal_entry_charge(b);
        prop_assert!(ca >= JOURNAL_ENTRY_OVERHEAD_BYTES);
        if a <= b {
            prop_assert!(ca <= cb);
        }
    }
}

#[test]
fn world_limits_and_powers_constants_hold() {
    assert_eq!(WorldPowers::NAMED.len(), 9);
    assert_eq!(power_to_change_tag(MUTED_TAG), WorldPowers::MUTE);
    assert!(MAX_WORLD_MODULE_BYTES > 0);
    assert!(DEFAULT_WORLD_TOTAL_MEMORY_BYTES >= WORLD_MEMORY_BASE_BYTES);
}
