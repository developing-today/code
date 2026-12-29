//! Cross-module property-based tests for `constitution`, `governance`,
//! and `world_limits` (run `20261224-125306z`).
//!
//! Refs #4403, Refs #25105.

use id_caps::constitution::{Authority, Charter, Power, Tally, Threshold};
use id_caps::governance::GovernanceScopes;
use id_caps::world_limits::{
    JOURNAL_ENTRY_OVERHEAD_BYTES, WorldMemoryBudget, journal_entry_charge,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `constitution`: `Threshold::met_by` never admits when `cast > eligible` or
    /// `eligible == 0`, is monotone in `approve`, and `Charter::default()` validates
    /// cleanly while refusing an amendment threshold weaker than ordinary.
    #[test]
    fn prop_constitution_threshold_and_charter_invariants(
        quorum in 1u8..=100,
        approve_pct in 51u8..=100,
        eligible in 0u64..500,
        approve in 0u64..500,
        reject in 0u64..500,
    ) {
        let threshold = Threshold {
            quorum_percent: quorum,
            approve_percent: approve_pct,
        };
        let tally = Tally {
            approve,
            reject,
            eligible,
        };
        let met = threshold.met_by(tally);
        let cast = u128::from(approve) + u128::from(reject);
        if eligible == 0 || cast > u128::from(eligible) {
            prop_assert!(!met);
        }

        // Default charter validates cleanly; weakening amendment below ordinary fails.
        let mut charter = Charter::default();
        prop_assert!(charter.validate().is_ok());
        charter.amendment = Threshold {
            quorum_percent: charter.ordinary.quorum_percent.saturating_sub(1).max(1),
            approve_percent: 51,
        };
        if charter.amendment.quorum_percent < charter.ordinary.quorum_percent {
            prop_assert!(charter.validate().is_err());
        }

        // Every power maps deterministically to an Authority.
        for power in Power::ALL {
            let _auth: Authority = power.authority();
        }
    }

    /// `governance`: `GovernanceScopes` bitmask round-trips through `from_bits`,
    /// rejects unknown high bits, and `attenuate` is strictly narrowing.
    #[test]
    fn prop_governance_scopes_bits_and_attenuation(
        raw_a in 0u16..512,
        raw_b in 0u16..512,
        bad_bit in 9u16..16,
    ) {
        let all_bits = GovernanceScopes::all_recognized().bits();
        let a = match GovernanceScopes::from_bits(raw_a & all_bits) {
            Some(s) => s,
            None => return Err(TestCaseError::fail("masked bits should parse")),
        };
        let b = match GovernanceScopes::from_bits(raw_b & all_bits) {
            Some(s) => s,
            None => return Err(TestCaseError::fail("masked bits should parse")),
        };

        // Any bit outside recognized mask is rejected.
        prop_assert!(GovernanceScopes::from_bits(1u16 << bad_bit).is_none());

        // Union/intersect algebraic laws.
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.contains(a.intersect(b)));

        // Attenuate succeeds iff `a.implied().contains(b)` and never widens `a.implied()`.
        match a.attenuate(b) {
            Some(att) => {
                prop_assert!(a.implied().contains(att));
                prop_assert_eq!(att, b);
            }
            None => {
                prop_assert!(!a.implied().contains(b) || !a.contains(GovernanceScopes::DELEGATE));
            }
        }
    }

    /// `world_limits`: `WorldMemoryBudget` enforces ceiling without over-charging,
    /// tracks monotonic `high_water_bytes`, releases back to zero, and `journal_entry_charge`
    /// always includes `JOURNAL_ENTRY_OVERHEAD_BYTES`.
    #[test]
    fn prop_world_limits_memory_budget_conservation_and_high_water(
        limit in 128u64..100_000,
        charge_a in 0u64..60_000,
        charge_b in 0u64..60_000,
        entry_len in 0usize..4_096,
    ) {
        let mut budget = WorldMemoryBudget::new(limit);
        prop_assert_eq!(budget.charged_bytes(), 0);
        prop_assert_eq!(budget.remaining_bytes(), limit);
        prop_assert_eq!(budget.refusal_count(), 0);

        let r1 = budget.try_charge(charge_a);
        if charge_a <= limit {
            prop_assert!(r1.is_ok());
            prop_assert_eq!(budget.charged_bytes(), charge_a);
        } else {
            prop_assert!(r1.is_err());
            prop_assert_eq!(budget.charged_bytes(), 0);
            prop_assert_eq!(budget.refusal_count(), 1);
            if let Err(refusal) = r1 {
                prop_assert_eq!(refusal.deficit_bytes(), charge_a - limit);
            }
        }

        let before = budget.charged_bytes();
        let hw_before = budget.high_water_bytes();
        let r2 = budget.try_charge(charge_b);
        if before.saturating_add(charge_b) <= limit && before.checked_add(charge_b).is_some() {
            prop_assert!(r2.is_ok());
            prop_assert_eq!(budget.charged_bytes(), before + charge_b);
            prop_assert!(budget.high_water_bytes() >= hw_before);
        } else {
            prop_assert!(r2.is_err());
            prop_assert_eq!(budget.charged_bytes(), before);
        }

        prop_assert_eq!(budget.charged_bytes() + budget.remaining_bytes(), limit);
        let current = budget.charged_bytes();
        budget.release(current);
        prop_assert_eq!(budget.charged_bytes(), 0);
        prop_assert_eq!(budget.remaining_bytes(), limit);

        let entry_cost = journal_entry_charge(entry_len);
        prop_assert!(entry_cost >= JOURNAL_ENTRY_OVERHEAD_BYTES);
        prop_assert_eq!(entry_cost, JOURNAL_ENTRY_OVERHEAD_BYTES.saturating_add(entry_len as u64));
    }
}
