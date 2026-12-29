//! Cross-module property-based test suite: `quota_cap` x `account_quota` x `world_limits`.
//!
//! Verifies the `AccountQuotas` -> `ResourceVector::from_account_quotas` bridge,
//! `ResourceVector::laptop_default` consistency with crate defaults, and
//! `WorldMemoryBudget` / `FuelRateBudget` monotonic accounting invariants.

use std::time::{Duration, Instant};

use id_caps::account_quota::{
    AccountQuotas, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES,
    DEFAULT_ACCOUNT_MAX_WORLDS,
};
use id_caps::quota_cap::{
    DEFAULT_LAPTOP_EGRESS_BPS, DEFAULT_LAPTOP_INGRESS_BPS, ResourceDimension, ResourceVector,
};
use id_caps::world_limits::{
    DEFAULT_WORLD_TOTAL_MEMORY_BYTES, JOURNAL_ENTRY_OVERHEAD_BYTES, WorldMemoryBudget,
    journal_entry_charge,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn account_quotas_bridge_preserves_nonzero_and_dominance_invariants(
        max_worlds in 0u32..10_000,
        max_storage_bytes in 0u64..10_000_000_000,
        max_fuel_per_second in 0u64..10_000_000_000,
        memory_bytes in 1u64..10_000_000_000,
        ingress_bps in 1u64..1_000_000_000,
        egress_bps in 1u64..1_000_000_000,
    ) {
        let quotas = AccountQuotas {
            max_worlds,
            max_storage_bytes,
            max_fuel_per_second,
        };
        let valid = quotas.validate().is_ok();
        prop_assert_eq!(
            valid,
            max_worlds > 0 && max_storage_bytes > 0 && max_fuel_per_second > 0
        );

        let vec = ResourceVector::from_account_quotas(
            &quotas,
            memory_bytes,
            ingress_bps,
            egress_bps,
        );
        prop_assert_eq!(vec.get(ResourceDimension::ComputeFuel), max_fuel_per_second);
        prop_assert_eq!(vec.get(ResourceDimension::MemoryBytes), memory_bytes);
        prop_assert_eq!(vec.get(ResourceDimension::StorageBytes), max_storage_bytes);
        prop_assert_eq!(vec.get(ResourceDimension::IngressBandwidthBps), ingress_bps);
        prop_assert_eq!(vec.get(ResourceDimension::EgressBandwidthBps), egress_bps);
        prop_assert_eq!(vec.get(ResourceDimension::ConcurrentSlots), u64::from(max_worlds));

        // Valid AccountQuotas with positive memory/bandwidth produces an all_nonzero DRF pool
        prop_assert_eq!(vec.all_nonzero(), valid);

        // Laptop default matches canonical crate constants exactly
        let laptop = ResourceVector::laptop_default();
        prop_assert_eq!(laptop.compute_fuel, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND);
        prop_assert_eq!(laptop.memory_bytes, DEFAULT_WORLD_TOTAL_MEMORY_BYTES);
        prop_assert_eq!(laptop.storage_bytes, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES);
        prop_assert_eq!(laptop.ingress_bandwidth_bps, DEFAULT_LAPTOP_INGRESS_BPS);
        prop_assert_eq!(laptop.egress_bandwidth_bps, DEFAULT_LAPTOP_EGRESS_BPS);
        prop_assert_eq!(laptop.concurrent_slots, u64::from(DEFAULT_ACCOUNT_MAX_WORLDS));
        prop_assert!(laptop.all_nonzero());
    }

    #[test]
    fn world_memory_budget_and_fuel_rate_budget_enforce_ceilings_and_high_water(
        mem_limit in 1024u64..1_000_000,
        entry_lens in prop::collection::vec(0usize..100_000, 1..20),
        fuel_limit in 100u64..100_000,
        fuel_charges in prop::collection::vec(0u64..50_000, 1..10),
    ) {
        let mut mem = WorldMemoryBudget::new(mem_limit);
        let mut expected_charged = 0u64;
        let mut expected_high_water = 0u64;
        let mut expected_refusals = 0u64;

        for len in entry_lens {
            let charge = journal_entry_charge(len);
            prop_assert!(charge >= JOURNAL_ENTRY_OVERHEAD_BYTES);
            if expected_charged.saturating_add(charge) <= mem_limit {
                prop_assert!(mem.try_charge(charge).is_ok());
                expected_charged += charge;
                if expected_charged > expected_high_water {
                    expected_high_water = expected_charged;
                }
            } else {
                prop_assert!(mem.try_charge(charge).is_err());
                expected_refusals += 1;
            }
            prop_assert_eq!(mem.charged_bytes(), expected_charged);
            prop_assert_eq!(mem.high_water_bytes(), expected_high_water);
            prop_assert_eq!(mem.refusal_count(), expected_refusals);
        }

        // Releasing all charged bytes brings charged_bytes to 0 without lowering high_water_bytes
        mem.release(expected_charged);
        prop_assert_eq!(mem.charged_bytes(), 0);
        prop_assert_eq!(mem.high_water_bytes(), expected_high_water);

        // FuelRateBudget from AccountQuotas enforces per-window ceiling and resets after 1s
        let quotas = AccountQuotas {
            max_worlds: 1,
            max_storage_bytes: 1,
            max_fuel_per_second: fuel_limit,
        };
        let mut fuel_budget = quotas.fuel_budget();
        let t0 = Instant::now();
        let mut in_window = 0u64;
        for amt in fuel_charges {
            if in_window.saturating_add(amt) <= fuel_limit {
                prop_assert!(fuel_budget.try_charge(t0, amt).is_ok());
                in_window += amt;
            } else {
                prop_assert!(fuel_budget.try_charge(t0, amt).is_err());
            }
            prop_assert_eq!(fuel_budget.charged_in_window(), in_window);
        }
        // Advancing past FUEL_RATE_WINDOW (1s) admits a fresh charge up to fuel_limit
        let t1 = t0 + Duration::from_secs(2);
        prop_assert!(fuel_budget.try_charge(t1, fuel_limit).is_ok());
        prop_assert_eq!(fuel_budget.charged_in_window(), fuel_limit);
    }
}
