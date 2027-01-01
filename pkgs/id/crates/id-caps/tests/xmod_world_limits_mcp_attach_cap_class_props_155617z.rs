//! Cross-module property-based tests spanning `world_limits`,
//! `mcp_attach`, and `cap_class` in `id-caps`.
//!
//! Producer batch: `id-caps-world-limits-mcp-attach-cap-class-props-155617z-v1`
//! (Refs #20785, Refs #4403).
//!
//! ABI boundary: pure Rust cross-module property-based test; defines no `extern`
//! FFI exports, host shims, or Roc platform bindings. Audited against
//! `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
//! and `pkgs/id/examples/roc-stdio/platform.roc` (zero FFI/binding drift).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_class::{
    CAP_CLASSES, CLASS_NONE, UNKNOWN_CAP_CLASS, cap_class, is_known_cap_class, resolve_cap_class,
};
use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpDetachRefusal, McpPublicationResolver, McpResolution,
    RemovabilityPolicy,
};
use id_caps::world_caps::{CATALOG, PROVIDER_REGISTRY};
use id_caps::world_limits::{
    JOURNAL_ENTRY_OVERHEAD_BYTES, WorldMemoryBudget, WorldMemoryBudgetRefusal, journal_entry_charge,
};
use proptest::prelude::*;

struct MapResolver {
    outcomes: BTreeMap<String, McpResolution>,
}

impl McpPublicationResolver for MapResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        self.outcomes
            .get(target)
            .cloned()
            .unwrap_or_else(|| McpResolution::Unresolved {
                reason: "not found".to_owned(),
            })
    }
}

fn arb_origin() -> impl Strategy<Value = AttachOrigin> {
    prop_oneof![
        Just(AttachOrigin::Config),
        Just(AttachOrigin::Flag),
        Just(AttachOrigin::AdminRuntime),
        Just(AttachOrigin::FleetBoot),
    ]
}

fn arb_target() -> impl Strategy<Value = String> {
    "mcp/[a-z][a-z0-9_-]{1,10}"
}

fn arb_catalog_cap() -> impl Strategy<Value = String> {
    (0..CATALOG.len()).prop_map(|idx| CATALOG[idx].to_owned())
}

fn arb_catalog_set(max_len: usize) -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(arb_catalog_cap(), 0..=max_len)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// 1. `WorldMemoryBudget` maintains `charged <= limit`, monotone `high_water`,
    /// atomic refusal accounting, and `0..=10_000` basis-point utilization bounds.
    #[test]
    fn prop_world_memory_budget_charge_release_invariants(
        limit in 0u64..=1_000_000,
        ops in prop::collection::vec((any::<bool>(), 0u64..=300_000), 1..=24),
    ) {
        let mut budget = WorldMemoryBudget::new(limit);
        let mut prev_high_water = 0u64;
        let mut expected_refusals = 0u64;

        for (is_charge, amount) in ops {
            if is_charge {
                let before_charged = budget.charged_bytes();
                let before_hw = budget.high_water_bytes();
                match budget.try_charge(amount) {
                    Ok(()) => {
                        prop_assert_eq!(budget.charged_bytes(), before_charged + amount);
                        prop_assert!(budget.charged_bytes() <= budget.limit_bytes());
                    }
                    Err(refusal) => {
                        expected_refusals += 1;
                        prop_assert_eq!(
                            refusal,
                            WorldMemoryBudgetRefusal {
                                limit_bytes: limit,
                                charged_bytes: before_charged,
                                requested_bytes: amount,
                            }
                        );
                        prop_assert_eq!(budget.charged_bytes(), before_charged);
                        prop_assert_eq!(budget.high_water_bytes(), before_hw);
                    }
                }
            } else {
                let before_charged = budget.charged_bytes();
                budget.release(amount);
                prop_assert_eq!(budget.charged_bytes(), before_charged.saturating_sub(amount));
            }

            prop_assert!(budget.charged_bytes() <= budget.limit_bytes());
            prop_assert!(budget.high_water_bytes() >= prev_high_water);
            prop_assert!(budget.high_water_bytes() >= budget.charged_bytes());
            prev_high_water = budget.high_water_bytes();

            prop_assert_eq!(budget.refusal_count(), expected_refusals);
            prop_assert_eq!(budget.has_refusals(), expected_refusals > 0);
            prop_assert_eq!(
                budget.remaining_bytes(),
                budget.limit_bytes().saturating_sub(budget.charged_bytes())
            );
            prop_assert!(budget.utilization_bps() <= 10_000);
            prop_assert!(budget.high_water_bps() <= 10_000);
            prop_assert!(budget.utilization_bps() <= budget.high_water_bps());
        }
    }

    /// 2. `WorldMemoryBudget` rejects `u64::MAX` overflow cleanly, saturates
    /// `remaining_bytes` and `utilization_bps` when lowered below current charge,
    /// and never underflows on over-release.
    #[test]
    fn prop_world_memory_budget_overflow_and_lowered_limit_saturate_safely(
        limit in 10u64..=500_000,
        charge_frac in 1u64..=10,
    ) {
        let mut budget = WorldMemoryBudget::new(limit);
        let initial = (limit / 10).saturating_mul(charge_frac).max(1).min(limit);
        prop_assert!(budget.try_charge(initial).is_ok());

        let overflow = budget.try_charge(u64::MAX);
        prop_assert!(overflow.is_err());
        prop_assert_eq!(budget.charged_bytes(), initial);
        prop_assert_eq!(budget.refusal_count(), 1);

        let lowered = initial.saturating_sub(1);
        budget.set_limit_bytes(lowered);
        prop_assert_eq!(budget.remaining_bytes(), 0);
        prop_assert!(budget.is_at_limit());
        prop_assert_eq!(budget.utilization_bps(), 10_000);

        budget.release(u64::MAX);
        prop_assert_eq!(budget.charged_bytes(), 0);
    }

    /// 3. `journal_entry_charge` is monotone in payload size and always includes
    /// at least `JOURNAL_ENTRY_OVERHEAD_BYTES`.
    #[test]
    fn prop_journal_entry_charge_monotonic_and_overhead_bounded(
        len_a in 0usize..=1_000_000,
        delta in 0usize..=1_000_000,
    ) {
        let len_b = len_a.saturating_add(delta);
        let charge_a = journal_entry_charge(len_a);
        let charge_b = journal_entry_charge(len_b);
        prop_assert!(charge_a >= JOURNAL_ENTRY_OVERHEAD_BYTES);
        prop_assert!(charge_a <= charge_b);
        prop_assert_eq!(
            charge_a,
            (len_a as u64).saturating_add(JOURNAL_ENTRY_OVERHEAD_BYTES)
        );
    }

    /// 4. Every entry in `CAP_CLASSES` has a unique id, resolves to itself, and
    /// `CLASS_NONE` is the unique non-disclosing (messageless) capability class.
    #[test]
    fn prop_cap_class_table_uniqueness_and_messageless_only_none(
        idx in 0..CAP_CLASSES.len(),
    ) {
        let mut ids = BTreeSet::new();
        for class in CAP_CLASSES {
            prop_assert!(ids.insert(class.id));
        }

        let class = &CAP_CLASSES[idx];
        prop_assert_eq!(cap_class(class.id), Some(class));
        prop_assert_eq!(resolve_cap_class(class.id), class);
        prop_assert!(is_known_cap_class(class.id));
        prop_assert_eq!(!class.disclosing(), class.is_none());
        prop_assert_eq!(class.is_none(), class.id == CLASS_NONE);
    }

    /// 5. Unknown class ids and unregistered capability names fail closed to
    /// `UNKNOWN_CAP_CLASS`, while every registered provider resolves to a known class.
    #[test]
    fn prop_cap_class_unknown_and_registry_fail_closed(
        bad_id in "unregistered\\.[a-z0-9_]{2,12}",
        entry_idx in 0..PROVIDER_REGISTRY.entries().len(),
    ) {
        prop_assert_eq!(cap_class(&bad_id), None);
        prop_assert!(!is_known_cap_class(&bad_id));
        let resolved = resolve_cap_class(&bad_id);
        prop_assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
        prop_assert!(resolved.is_unknown());
        prop_assert!(resolved.disclosing());

        prop_assert_eq!(PROVIDER_REGISTRY.class_for_name(&bad_id), &UNKNOWN_CAP_CLASS);

        let entry = &PROVIDER_REGISTRY.entries()[entry_idx];
        let known_class = PROVIDER_REGISTRY.class_for_name(entry.name);
        prop_assert!(is_known_cap_class(known_class.id));
        prop_assert!(!known_class.is_unknown());
    }

    /// 6. `McpAttachRegistry::attach` partitions every input target into exactly
    /// one outcome bucket in `AttachReport` and tracks `has_staged()`.
    #[test]
    fn prop_mcp_attach_report_partitions_every_input_target_in_order(
        valid_targets in prop::collection::btree_set(arb_target(), 1..=3),
        not_mcp_target in "plain/[a-z]{2,8}",
        unresolved_target in "missing/[a-z]{2,8}",
        empty_ep_target in "empty/[a-z]{2,8}",
        origin in arb_origin(),
    ) {
        let mut outcomes = BTreeMap::new();
        for t in &valid_targets {
            outcomes.insert(
                t.clone(),
                McpResolution::Mcp {
                    endpoint: format!("https://mcp.local/{t}"),
                },
            );
        }
        outcomes.insert(not_mcp_target.clone(), McpResolution::NotMcp);
        outcomes.insert(
            empty_ep_target.clone(),
            McpResolution::Mcp {
                endpoint: "   ".to_owned(),
            },
        );
        let resolver = MapResolver { outcomes };

        let mut inputs: Vec<String> = valid_targets.iter().cloned().collect();
        if let Some(first) = valid_targets.iter().next() {
            inputs.push(first.clone()); // duplicate -> already_attached
        }
        inputs.push(not_mcp_target);
        inputs.push(unresolved_target);
        inputs.push(empty_ep_target);
        inputs.push("   ".to_owned()); // invalid

        let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
        let report = reg.attach(&inputs, origin, &resolver);

        let total_bucketed = report.staged.len()
            + report.already_attached.len()
            + report.not_mcp.len()
            + report.unresolved.len()
            + report.invalid.len();
        prop_assert_eq!(total_bucketed, inputs.len());
        prop_assert_eq!(report.staged.len(), valid_targets.len());
        prop_assert_eq!(report.already_attached.len(), 1);
        prop_assert_eq!(report.not_mcp.len(), 1);
        prop_assert_eq!(report.unresolved.len(), 2);
        prop_assert_eq!(report.invalid.len(), 1);
        prop_assert!(reg.has_staged());
    }

    /// 7. `McpTickSnapshot` isolates earlier ticks from later staged changes,
    /// advances `tick` monotonically, and sets `list_changed` iff `entries` changed.
    #[test]
    fn prop_mcp_attach_tick_snapshot_isolation_and_list_changed(
        t1 in arb_target(),
        t2 in arb_target(),
    ) {
        prop_assume!(t1 != t2);
        let mut outcomes = BTreeMap::new();
        outcomes.insert(
            t1.clone(),
            McpResolution::Mcp {
                endpoint: "ep-1".to_owned(),
            },
        );
        outcomes.insert(
            t2.clone(),
            McpResolution::Mcp {
                endpoint: "ep-2".to_owned(),
            },
        );
        let resolver = MapResolver { outcomes };

        let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
        let snap0 = reg.begin_tick();
        prop_assert_eq!(snap0.tick, 1);
        prop_assert!(!snap0.list_changed);
        prop_assert!(snap0.entries.is_empty());

        let _ = reg.attach([&t1], AttachOrigin::AdminRuntime, &resolver);
        prop_assert!(reg.has_staged());
        // Earlier snapshot unaffected.
        prop_assert!(snap0.get(&t1).is_none());

        let snap1 = reg.begin_tick();
        prop_assert_eq!(snap1.tick, 2);
        prop_assert!(snap1.list_changed);
        prop_assert!(!reg.has_staged());
        prop_assert!(snap1.get(&t1).is_some());
        prop_assert!(snap1.get(&t2).is_none());

        let snap2 = reg.begin_tick();
        prop_assert_eq!(snap2.tick, 3);
        prop_assert!(!snap2.list_changed);
        prop_assert_eq!(&snap2.entries, &snap1.entries);
    }

    /// 8. `McpAttachRegistry::detach` enforces `RemovabilityPolicy`, refuses
    /// unattached targets with `NotAttached`, and cleanly withdraws staged attaches.
    #[test]
    fn prop_mcp_detach_enforces_removability_policy_and_staged_withdrawal(
        target in arb_target(),
        origin in arb_origin(),
        allow_detach in any::<bool>(),
    ) {
        let mut outcomes = BTreeMap::new();
        outcomes.insert(
            target.clone(),
            McpResolution::Mcp {
                endpoint: "ep-detach".to_owned(),
            },
        );
        let resolver = MapResolver { outcomes };

        let policy = RemovabilityPolicy::default().with(origin, allow_detach);
        let mut reg = McpAttachRegistry::new(policy);
        prop_assert_eq!(reg.removable(origin), allow_detach);
        prop_assert_eq!(reg.detach(&target), Err(McpDetachRefusal::NotAttached));

        let _ = reg.attach([&target], origin, &resolver);
        if allow_detach {
            prop_assert!(reg.detach(&target).is_ok());
            // Withdrawing a staged-only attach leaves no staged changes.
            prop_assert!(!reg.has_staged());
            let snap = reg.begin_tick();
            prop_assert!(!snap.list_changed);
            prop_assert!(snap.entries.is_empty());
        } else {
            prop_assert_eq!(
                reg.detach(&target),
                Err(McpDetachRefusal::NotRemovable { origin })
            );
            let snap = reg.begin_tick();
            prop_assert!(snap.list_changed);
            prop_assert!(snap.get(&target).is_some());
        }
    }

    /// 9. Cross-module bridge (`mcp_attach` × `world_limits`): charging
    /// `journal_entry_charge` for each applied `McpTickSnapshot` entry fits
    /// exact-limit budgets with 10,000 bps utilization and refuses any extra byte.
    #[test]
    fn prop_mcp_attach_snapshot_entries_charge_bounded_world_memory_budget(
        targets in prop::collection::btree_set(arb_target(), 1..=5),
    ) {
        let mut outcomes = BTreeMap::new();
        for t in &targets {
            outcomes.insert(
                t.clone(),
                McpResolution::Mcp {
                    endpoint: format!("https://ep.local/{t}"),
                },
            );
        }
        let resolver = MapResolver { outcomes };
        let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
        let _ = reg.attach(&targets, AttachOrigin::FleetBoot, &resolver);
        let snap = reg.begin_tick();

        let total_charge: u64 = snap
            .entries
            .values()
            .map(|e| journal_entry_charge(e.target.len() + e.endpoint.len()))
            .sum();

        let mut budget = WorldMemoryBudget::new(total_charge);
        for entry in snap.entries.values() {
            let c = journal_entry_charge(entry.target.len() + entry.endpoint.len());
            prop_assert!(budget.try_charge(c).is_ok());
        }
        prop_assert_eq!(budget.remaining_bytes(), 0);
        prop_assert_eq!(budget.utilization_bps(), 10_000);
        prop_assert!(budget.try_charge(1).is_err());
        prop_assert_eq!(budget.refusal_count(), 1);
    }

    /// 10. Cross-module bridge (`cap_class` × `world_limits`): every capability
    /// in `CATALOG` resolves to a known `CapClass`, and charging class-disclosure
    /// records against `WorldMemoryBudget::default()` never triggers refusals.
    #[test]
    fn prop_catalog_cap_classes_and_budget_accounting_consistency(
        caps in arb_catalog_set(10),
    ) {
        let mut budget = WorldMemoryBudget::default();
        for cap in &caps {
            let class = PROVIDER_REGISTRY.class_for_name(cap);
            prop_assert!(is_known_cap_class(class.id));
            prop_assert!(!class.is_unknown());
            let charge = journal_entry_charge(class.id.len());
            prop_assert!(budget.try_charge(charge).is_ok());
        }
        prop_assert!(!budget.has_refusals());
        prop_assert_eq!(budget.charged_bytes(), budget.high_water_bytes());
    }
}
