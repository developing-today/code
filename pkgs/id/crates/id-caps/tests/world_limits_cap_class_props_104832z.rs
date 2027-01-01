//! Property-based tests for `world_limits` and `cap_class`
//! (Run 104832z; Refs #4403, Refs #25105).

use std::collections::BTreeSet;

use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CAP_CLASSES, CLASS_NONE, CLASS_UNKNOWN, UNKNOWN_CAP_CLASS, cap_class,
    is_known_cap_class, resolve_cap_class,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_caps::world_limits::{
    JOURNAL_ENTRY_OVERHEAD_BYTES, RuntimeLimits, WorldExecutionProfile, WorldMemoryBudget,
    journal_entry_charge,
};
use proptest::prelude::*;

const ONE_WASM_PAGE: u64 = 64 * 1024;
const SIXTEEN_MIB: u64 = 16 * 1024 * 1024;

proptest! {
    #[test]
    fn journal_entry_charge_is_monotone_and_saturates(
        a in any::<usize>(),
        b in any::<usize>(),
    ) {
        let ca = journal_entry_charge(a);
        let cb = journal_entry_charge(b);
        prop_assert!(ca >= JOURNAL_ENTRY_OVERHEAD_BYTES);
        prop_assert!(cb >= JOURNAL_ENTRY_OVERHEAD_BYTES);
        if a <= b {
            prop_assert!(ca <= cb);
        } else {
            prop_assert!(ca >= cb);
        }
        prop_assert_eq!(journal_entry_charge(usize::MAX), u64::MAX);
    }

    #[test]
    fn world_memory_budget_maintains_accounting_invariants(
        limit in 0_u64..100_000,
        ops in prop::collection::vec((any::<bool>(), 0_u64..40_000), 1..40),
    ) {
        let mut budget = WorldMemoryBudget::new(limit);
        prop_assert_eq!(budget.limit_bytes(), limit);
        prop_assert_eq!(budget.charged_bytes(), 0);
        prop_assert_eq!(budget.high_water_bytes(), 0);
        prop_assert_eq!(budget.refusal_count(), 0);
        prop_assert!(!budget.has_refusals());

        let mut expected_refusals = 0_u64;
        for (is_charge, amount) in ops {
            let before_charged = budget.charged_bytes();
            let before_hwm = budget.high_water_bytes();
            if is_charge {
                match budget.try_charge(amount) {
                    Ok(()) => {
                        prop_assert_eq!(budget.charged_bytes(), before_charged + amount);
                        prop_assert!(budget.charged_bytes() <= limit);
                        prop_assert_eq!(budget.high_water_bytes(), before_hwm.max(budget.charged_bytes()));
                    }
                    Err(refusal) => {
                        expected_refusals += 1;
                        prop_assert_eq!(budget.charged_bytes(), before_charged);
                        prop_assert_eq!(budget.high_water_bytes(), before_hwm);
                        prop_assert_eq!(refusal.limit_bytes, limit);
                        prop_assert_eq!(refusal.charged_bytes, before_charged);
                        prop_assert_eq!(refusal.requested_bytes, amount);
                        prop_assert_eq!(
                            refusal.deficit_bytes(),
                            before_charged.saturating_add(amount).saturating_sub(limit)
                        );
                        let rendered = format!("{refusal}");
                        prop_assert!(rendered.contains(&limit.to_string()));
                    }
                }
            } else {
                budget.release(amount);
                prop_assert_eq!(budget.charged_bytes(), before_charged.saturating_sub(amount));
                prop_assert_eq!(budget.high_water_bytes(), before_hwm);
            }

            prop_assert!(budget.charged_bytes() <= budget.limit_bytes());
            prop_assert_eq!(budget.remaining_bytes(), budget.limit_bytes() - budget.charged_bytes());
            prop_assert_eq!(budget.is_at_limit(), budget.charged_bytes() == budget.limit_bytes());
            prop_assert_eq!(budget.refusal_count(), expected_refusals);
            prop_assert_eq!(budget.has_refusals(), expected_refusals > 0);
            prop_assert!(budget.utilization_bps() <= 10_000);
            prop_assert!(budget.high_water_bps() <= 10_000);
        }
    }

    #[test]
    fn execution_profile_resolve_never_exceeds_hard_ceilings(
        wasm_fuel in proptest::option::of(1_u64..1_000_000_000),
        wasm_mem in proptest::option::of(ONE_WASM_PAGE..(512 * 1024 * 1024)),
        wasm_msg in proptest::option::of(1_u64..(64 * 1024 * 1024)),
        native_mem in proptest::option::of(SIXTEEN_MIB..(2 * 1024 * 1024 * 1024)),
        native_cpu in proptest::option::of(1_u64..3600),
        native_deadline in proptest::option::of(1_u64..600_000),
        total_mem in proptest::option::of(1_u64..(512 * 1024 * 1024)),
    ) {
        let hard = RuntimeLimits::default();
        let profile = WorldExecutionProfile {
            wasm_fuel,
            wasm_memory_bytes: wasm_mem,
            wasm_message_bytes: wasm_msg,
            native_memory_bytes: native_mem,
            native_cpu_seconds: native_cpu,
            native_call_deadline_ms: native_deadline,
            total_memory_bytes: total_mem,
        };
        prop_assert!(profile.validate().is_ok());
        let Ok(resolved) = profile.resolve(hard) else {
            prop_assert!(false, "valid profile must resolve against default RuntimeLimits");
            return Ok(());
        };
        prop_assert!(resolved.total_memory_bytes <= hard.total_memory_bytes);
        prop_assert!(resolved.native.memory_bytes <= hard.native.memory_bytes);
        prop_assert!(resolved.native.cpu_seconds <= hard.native.cpu_seconds);
        prop_assert!(resolved.native.call_deadline <= hard.native.call_deadline);
        prop_assert_eq!(resolved.guest_burn_concurrency, hard.guest_burn_concurrency);
        prop_assert_eq!(
            resolved.guest_burn_per_account_concurrency,
            hard.guest_burn_per_account_concurrency
        );
    }

    #[test]
    fn cap_class_lookup_fails_closed_for_unknown_ids(
        suffix in "[a-z0-9]{4,12}",
    ) {
        let bogus_class = format!("unknown.class.{suffix}");
        prop_assert_eq!(cap_class(&bogus_class), None);
        prop_assert!(!is_known_cap_class(&bogus_class));
        let resolved = resolve_cap_class(&bogus_class);
        prop_assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
        prop_assert!(resolved.is_unknown());
        prop_assert!(resolved.disclosing());
        prop_assert!(!resolved.is_none());

        let bogus_provider = format!("unknown.provider.{suffix}");
        let by_name = PROVIDER_REGISTRY.class_for_name(&bogus_provider);
        prop_assert_eq!(by_name, &UNKNOWN_CAP_CLASS);
    }
}

#[test]
fn cap_class_table_integrity_and_profile_floor_rejections() {
    assert_eq!(CAP_CLASS_TABLE_VERSION, 3);
    let mut seen = BTreeSet::new();
    for entry in CAP_CLASSES {
        assert!(
            seen.insert(entry.id),
            "duplicate cap class id: {}",
            entry.id
        );
        assert_eq!(cap_class(entry.id), Some(entry));
        assert_eq!(resolve_cap_class(entry.id), entry);
        assert!(is_known_cap_class(entry.id));
        if entry.id == CLASS_NONE {
            assert!(entry.is_none());
            assert!(!entry.disclosing());
        } else {
            assert!(!entry.is_none());
            assert!(entry.disclosing());
        }
        assert_eq!(entry.is_unknown(), entry.id == CLASS_UNKNOWN);
    }

    // Profile floor rejections
    assert!(
        WorldExecutionProfile {
            wasm_memory_bytes: Some(ONE_WASM_PAGE - 1),
            ..WorldExecutionProfile::default()
        }
        .validate()
        .is_err()
    );
    assert!(
        WorldExecutionProfile {
            native_memory_bytes: Some(SIXTEEN_MIB - 1),
            ..WorldExecutionProfile::default()
        }
        .validate()
        .is_err()
    );
    assert!(
        WorldExecutionProfile {
            total_memory_bytes: Some(0),
            ..WorldExecutionProfile::default()
        }
        .validate()
        .is_err()
    );
}
