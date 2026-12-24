#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `world_limits`, `world_manifest`, and `library_manifest`
//! (`id-caps` audit batch `20261223-085339z`, Refs #4403, Refs #25105).

use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest};
use id_caps::world_limits::{
    DEFAULT_WORLD_TOTAL_MEMORY_BYTES, JOURNAL_ENTRY_OVERHEAD_BYTES, MAX_WORLD_MODULE_BYTES,
    WORLD_MEMORY_BASE_BYTES, WorldMemoryBudget, journal_entry_charge,
};
use id_caps::world_manifest::{fold_reported_ceiling, parse as parse_world_manifest, round_trip};
use proptest::prelude::*;

proptest! {
    #[test]
    fn world_memory_budget_charge_release_and_high_water_invariants(
        limit in 1u64..1_000_000u64,
        charge_a in 0u64..500_000u64,
        charge_b in 0u64..500_000u64,
        release_amt in 0u64..1_000_000u64,
    ) {
        let mut budget = WorldMemoryBudget::new(limit);
        prop_assert_eq!(budget.limit_bytes(), limit);
        prop_assert_eq!(budget.charged_bytes(), 0);
        prop_assert_eq!(budget.high_water_bytes(), 0);
        prop_assert_eq!(budget.refusal_count(), 0);

        let res_a = budget.try_charge(charge_a);
        if charge_a <= limit {
            prop_assert!(res_a.is_ok());
            prop_assert_eq!(budget.charged_bytes(), charge_a);
            prop_assert_eq!(budget.high_water_bytes(), charge_a);
        } else {
            prop_assert!(res_a.is_err());
            prop_assert_eq!(budget.charged_bytes(), 0);
            prop_assert_eq!(budget.refusal_count(), 1);
        }

        let before_b = budget.charged_bytes();
        let before_refusals = budget.refusal_count();
        let res_b = budget.try_charge(charge_b);
        if before_b.saturating_add(charge_b) <= limit {
            prop_assert!(res_b.is_ok());
            prop_assert_eq!(budget.charged_bytes(), before_b + charge_b);
            prop_assert!(budget.high_water_bytes() >= budget.charged_bytes());
        } else {
            prop_assert!(res_b.is_err());
            prop_assert_eq!(budget.charged_bytes(), before_b);
            prop_assert_eq!(budget.refusal_count(), before_refusals + 1);
        }

        let peak = budget.high_water_bytes();
        let before_rel = budget.charged_bytes();
        budget.release(release_amt);
        prop_assert_eq!(budget.charged_bytes(), before_rel.saturating_sub(release_amt));
        prop_assert_eq!(budget.high_water_bytes(), peak);
    }

    #[test]
    fn journal_entry_charge_monotonic_and_includes_overhead(
        len_a in 0usize..65_536usize,
        len_b in 0usize..65_536usize,
    ) {
        let lo = len_a.min(len_b);
        let hi = len_a.max(len_b);
        prop_assert!(journal_entry_charge(lo) <= journal_entry_charge(hi));
        prop_assert!(journal_entry_charge(lo) >= JOURNAL_ENTRY_OVERHEAD_BYTES);
        prop_assert!(MAX_WORLD_MODULE_BYTES > 0);
        prop_assert!(DEFAULT_WORLD_TOTAL_MEMORY_BYTES > WORLD_MEMORY_BASE_BYTES);
    }

    #[test]
    fn world_manifest_parse_roundtrip_and_fold_ceiling(
        world_name in "[a-z][a-z0-9_-]{1,20}",
        custom_cap in r"[a-z]{3,12}\.[a-z]{3,12}",
    ) {
        let toml = format!("name = \"{world_name}\"\n");
        let parsed = parse_world_manifest(&toml).expect("minimal world manifest must parse");
        let rt = round_trip(&parsed).expect("world manifest round_trip must succeed");
        prop_assert_eq!(parsed, rt);

        let custom = vec![custom_cap];
        prop_assert_eq!(fold_reported_ceiling(custom.clone()), Some(custom));
    }

    #[test]
    fn library_manifest_enum_spellings_and_empty_rejection(
        whitespace in "[ \t\r\n]{0,16}",
    ) {
        prop_assert_eq!(LibraryKind::DllLibrary.as_str(), "dll-library");
        prop_assert_eq!(LibraryKind::SourceLibrary.as_str(), "source-library");
        prop_assert_eq!(LibraryKind::UrlLibrary.as_str(), "url-library");
        prop_assert_eq!(BuildMode::Dll.as_str(), "dll");
        prop_assert_eq!(BuildMode::CompileIn.as_str(), "compile-in");
        prop_assert_eq!(BuildMode::Dual.as_str(), "dual");
        prop_assert!(LibraryManifest::parse(&whitespace).is_err());
    }
}
