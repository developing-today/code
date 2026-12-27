//! Cross-module property-based tests for `world_limits` and `conformance_kit`
//! (#4403, #25105).
//!
//! Covers:
//! - `WorldMemoryBudget` charge/release/high-water/refusal/bps conservation invariants
//! - `journal_entry_charge` monotonicity and overhead floor
//! - `run_core_conformance_kit` deterministic pass invariants across arbitrary provider identities,
//!   epochs, and timestamps, plus `ConformanceReport` JSON round-trip and tamper detection
#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::conformance_kit::{ConformanceReport, ConformanceSuite, run_core_conformance_kit};
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    gemini_platform_declaration, roc_world_platform_declaration,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_caps::world_limits::{
    JOURNAL_ENTRY_OVERHEAD_BYTES, WorldMemoryBudget, journal_entry_charge,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_world_memory_budget_charge_release_and_high_water(
        limit in 1u64..=1_000_000u64,
        charges in prop::collection::vec(0u64..=300_000u64, 1..20),
        releases in prop::collection::vec(0u64..=200_000u64, 1..10),
    ) {
        let mut budget = WorldMemoryBudget::new(limit);
        prop_assert_eq!(budget.limit_bytes(), limit);
        prop_assert_eq!(budget.charged_bytes(), 0);
        prop_assert_eq!(budget.remaining_bytes(), limit);
        prop_assert_eq!(budget.high_water_bytes(), 0);
        prop_assert!(!budget.has_refusals());

        let mut expected_charged = 0u64;
        let mut expected_high_water = 0u64;
        let mut expected_refusals = 0u64;

        for amount in charges {
            match budget.try_charge(amount) {
                Ok(()) => {
                    expected_charged += amount;
                    expected_high_water = expected_high_water.max(expected_charged);
                    prop_assert!(expected_charged <= limit);
                }
                Err(refusal) => {
                    expected_refusals += 1;
                    prop_assert_eq!(refusal.limit_bytes, limit);
                    prop_assert_eq!(refusal.charged_bytes, expected_charged);
                    prop_assert_eq!(refusal.requested_bytes, amount);
                    prop_assert_eq!(
                        refusal.deficit_bytes(),
                        expected_charged.saturating_add(amount).saturating_sub(limit)
                    );
                }
            }
            prop_assert_eq!(budget.charged_bytes(), expected_charged);
            prop_assert_eq!(budget.high_water_bytes(), expected_high_water);
            prop_assert_eq!(budget.remaining_bytes(), limit.saturating_sub(expected_charged));
            prop_assert_eq!(budget.refusal_count(), expected_refusals);
            prop_assert_eq!(budget.has_refusals(), expected_refusals > 0);
            prop_assert_eq!(budget.is_at_limit(), expected_charged >= limit);
            prop_assert!(budget.utilization_bps() <= 10_000);
            prop_assert!(budget.high_water_bps() <= 10_000);
            prop_assert!(budget.high_water_bps() >= budget.utilization_bps());
        }

        for amount in releases {
            budget.release(amount);
            expected_charged = expected_charged.saturating_sub(amount);
            prop_assert_eq!(budget.charged_bytes(), expected_charged);
            // High-water mark never decreases on release.
            prop_assert_eq!(budget.high_water_bytes(), expected_high_water);
            prop_assert_eq!(budget.remaining_bytes(), limit.saturating_sub(expected_charged));
        }
    }

    #[test]
    fn prop_journal_entry_charge_monotone_with_overhead_floor(
        a in 0usize..=1_000_000usize,
        delta in 0usize..=1_000_000usize,
    ) {
        let ca = journal_entry_charge(a);
        let cb = journal_entry_charge(a.saturating_add(delta));
        prop_assert!(ca >= JOURNAL_ENTRY_OVERHEAD_BYTES);
        prop_assert!(cb >= ca);
    }

    #[test]
    fn prop_core_conformance_kit_passes_and_roundtrips_json(
        id_byte in 1u8..=255u8,
        epoch in 1u64..=10_000u64,
        ts in 1_700_000_000u64..=1_900_000_000u64,
        use_gemini in any::<bool>(),
    ) {
        let identity = ProviderIdentity([id_byte; 32]);
        let decl = if use_gemini {
            gemini_platform_declaration(identity, epoch, ts)
        } else {
            roc_world_platform_declaration(identity, epoch, ts)
        };

        let report = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);
        prop_assert!(report.all_passed());
        prop_assert_eq!(report.total, report.results.len());
        prop_assert_eq!(report.passed, report.total);
        prop_assert_eq!(report.failed, 0);
        prop_assert_eq!(report.platform.as_str(), decl.platform.as_str());

        // Every suite has non-empty results and sums to total.
        let suite_sum = report.by_suite(ConformanceSuite::DeclarationMatrix).len()
            + report.by_suite(ConformanceSuite::C1CapabilityHonesty).len()
            + report.by_suite(ConformanceSuite::C3SpecializationHonesty).len()
            + report.by_suite(ConformanceSuite::C4PreflightExpressionOracle).len();
        prop_assert_eq!(suite_sum, report.total);

        // JSON round-trip preserves report and all_passed.
        let json = serde_json::to_string(&report).unwrap();
        let decoded: ConformanceReport = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&decoded, &report);
        prop_assert!(decoded.all_passed());

        // Tampering with any row flips all_passed to false.
        let mut tampered = decoded;
        tampered.results[0].passed = false;
        prop_assert!(!tampered.all_passed());
    }
}
