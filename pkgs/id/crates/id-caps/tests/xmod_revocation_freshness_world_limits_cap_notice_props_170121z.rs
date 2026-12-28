//! Property-based tests covering `revocation_freshness`, `world_limits`, and
//! `cap_notice` invariants plus a cross-module freshness/limits/notice bridge.
//!
//! Producer Run 130 (`170121z`), base `098c69fb3e05e12ed6779e30d6bc669cca208c39`.
//! Refs #20785, Refs #4403.

use std::collections::BTreeSet;
use std::time::Duration;

use id_caps::cap_diff::CapDiff;
use id_caps::cap_notice::{
    GRANT_ON_USE_HONESTY_LINE, NoticeChoice, apply_choice, honesty_line_for_policy,
    notice_for_diff, uncomputable_notice,
};
use id_caps::revocation_freshness::{
    ContractConflict, FreshnessContract, FreshnessDecision, FreshnessRefusal, NamespaceContracts,
    PolicyPosition, decide,
};
use id_caps::world_caps::{CLIENT_FILE_READ_NAME, PROVIDER_REGISTRY};
use id_caps::world_limits::{
    JOURNAL_ENTRY_OVERHEAD_BYTES, RuntimeLimits, WORLD_MEMORY_BASE_BYTES, WorldExecutionProfile,
    WorldLimitArgs, WorldMemoryBudget, WorldMemoryBudgetRefusal, journal_entry_charge,
};
use id_core::freshness::{Frontier, InputFrontier, InputId};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug)]
struct TestLimitArgs {
    fuel: u64,
    memory_mib: u64,
    message_kib: u64,
    native_memory_mib: u64,
    native_cpu_secs: u64,
    native_deadline_ms: u64,
    total_memory_mib: u64,
    guest_burn_concurrency: usize,
    guest_burn_per_account: usize,
}

impl WorldLimitArgs for TestLimitArgs {
    fn world_fuel(&self) -> u64 {
        self.fuel
    }
    fn world_memory_mib(&self) -> u64 {
        self.memory_mib
    }
    fn world_message_kib(&self) -> u64 {
        self.message_kib
    }
    fn world_native_memory_mib(&self) -> u64 {
        self.native_memory_mib
    }
    fn world_native_cpu_secs(&self) -> u64 {
        self.native_cpu_secs
    }
    fn world_native_deadline_ms(&self) -> u64 {
        self.native_deadline_ms
    }
    fn world_total_memory_mib(&self) -> u64 {
        self.total_memory_mib
    }
    fn world_guest_burn_concurrency(&self) -> usize {
        self.guest_burn_concurrency
    }
    fn world_guest_burn_per_account_concurrency(&self) -> usize {
        self.guest_burn_per_account
    }
}

fn rel_frontier(name: &str, checkpoint: u64) -> Frontier {
    Frontier::from_inputs(vec![(
        InputId::new(name),
        InputFrontier::relation(checkpoint),
    )])
}

fn list_frontier(name: &str, head: u64, tomb: u64) -> Frontier {
    Frontier::from_inputs(vec![(
        InputId::new(name),
        InputFrontier::list(head, tomb),
    )])
}

proptest! {
    #[test]
    fn prop_revocation_freshness_serve_and_name_and_max_age(
        now in 10_000u64..1_000_000u64,
        max_age in 0u64..5_000u64,
        age_within in 0u64..=5_000u64,
        extra_stale in 1u64..5_000u64,
        future_delta in 1u64..5_000u64,
        checkpoint in 0u64..10_000u64,
    ) {
        let frontier = rel_frontier("revocations", checkpoint);
        let unconfirmed = PolicyPosition::unconfirmed(frontier.clone());

        // serve-and-name never refuses, even when unconfirmed.
        let open = FreshnessContract::serve_and_name();
        prop_assert!(!open.is_fail_closed());
        prop_assert_eq!(open.label(), "serve-and-name");
        let open_dec = decide("ns-open", &open, &unconfirmed, now);
        prop_assert!(open_dec.is_served());
        if let Some(pos) = open_dec.position() {
            prop_assert_eq!(pos.namespace.as_str(), "ns-open");
            prop_assert_eq!(pos.contract, "serve-and-name");
            prop_assert_eq!(pos.age_secs, None);
        }

        // max-age refuses unconfirmed views with NeverConfirmed.
        let bounded = FreshnessContract::max_age(max_age);
        prop_assert!(bounded.is_fail_closed());
        prop_assert_eq!(bounded.label(), "max-age");
        let unc_dec = decide("ns-bounded", &bounded, &unconfirmed, now);
        prop_assert_eq!(
            unc_dec.clone(),
            FreshnessDecision::Refuse(FreshnessRefusal::NeverConfirmed)
        );
        if let Some(refusal) = unc_dec.refusal() {
            prop_assert!(refusal.is_temporal());
            prop_assert!(!refusal.is_frontier_mismatch());
            prop_assert_eq!(refusal.code(), "policy_view_never_confirmed");
        }

        // Confirmed in the future is refused with ConfirmedInFuture.
        let future_at = now.saturating_add(future_delta);
        let future_pos = PolicyPosition::confirmed(frontier.clone(), future_at);
        prop_assert_eq!(
            decide("ns-bounded", &bounded, &future_pos, now),
            FreshnessDecision::Refuse(FreshnessRefusal::ConfirmedInFuture {
                confirmed_at: future_at,
                now,
            })
        );

        // Confirmed within max_age is served with exact age_secs.
        let bounded_age = age_within.min(max_age);
        let fresh_pos = PolicyPosition::confirmed(frontier.clone(), now - bounded_age);
        let fresh_dec = decide("ns-bounded", &bounded, &fresh_pos, now);
        prop_assert!(fresh_dec.is_served());
        if let Some(pos) = fresh_dec.position() {
            prop_assert_eq!(pos.age_secs, Some(bounded_age));
            prop_assert!(pos.describe().contains("max-age"));
        }

        // Confirmed strictly older than max_age is refused with Stale.
        let stale_age = max_age.saturating_add(extra_stale).min(now);
        if stale_age > max_age {
            let stale_pos = PolicyPosition::confirmed(frontier, now - stale_age);
            prop_assert_eq!(
                decide("ns-bounded", &bounded, &stale_pos, now),
                FreshnessDecision::Refuse(FreshnessRefusal::Stale {
                    age_secs: stale_age,
                    max_age_secs: max_age,
                })
            );
        }
    }

    #[test]
    fn prop_revocation_freshness_frontier_and_stricter_of_lattice(
        req_a in 1u64..5_000u64,
        req_b in 1u64..5_000u64,
        age_a in 10u64..5_000u64,
        age_b in 10u64..5_000u64,
        now in 20_000u64..100_000u64,
    ) {
        let ca = FreshnessContract::at_least(rel_frontier("rev", req_a)).with_max_age(age_a);
        let cb = FreshnessContract::at_least(rel_frontier("rev", req_b)).with_max_age(age_b);
        prop_assert_eq!(ca.label(), "max-age+at-least");

        // stricter_of is commutative and takes min(max_age) + max(frontier mark).
        let ab = ca.stricter_of(&cb);
        let ba = cb.stricter_of(&ca);
        prop_assert_eq!(ab.clone(), ba);
        prop_assert!(ab.is_ok());

        if let Ok(strict) = ab {
            prop_assert_eq!(strict.max_age_secs(), Some(age_a.min(age_b)));
            let max_req = req_a.max(req_b);

            // Meeting max_req and min_age is served.
            let ok_pos = PolicyPosition::confirmed(rel_frontier("rev", max_req), now);
            prop_assert!(decide("ns", &strict, &ok_pos, now).is_served());

            // Lagging below max_req is refused with Behind even when freshly confirmed.
            let lag_pos = PolicyPosition::confirmed(rel_frontier("rev", max_req - 1), now);
            let lag_dec = decide("ns", &strict, &lag_pos, now);
            prop_assert!(lag_dec.is_refused());
            if let Some(refusal) = lag_dec.refusal() {
                prop_assert!(refusal.is_frontier_mismatch());
                prop_assert_eq!(refusal.code(), "policy_view_behind_required");
            }

            // Missing the required input is refused with Behind.
            let empty_pos = PolicyPosition::confirmed(Frontier::new(), now);
            prop_assert!(decide("ns", &strict, &empty_pos, now).is_refused());

            // Diverged input kind (list vs relation) is refused with Diverged.
            let div_pos = PolicyPosition::confirmed(list_frontier("rev", max_req, 0), now);
            let div_dec = decide("ns", &strict, &div_pos, now);
            if let Some(refusal) = div_dec.refusal() {
                prop_assert!(refusal.is_frontier_mismatch());
                prop_assert_eq!(refusal.code(), "policy_view_diverged");
            } else {
                prop_assert!(false, "diverged frontier must refuse");
            }
        }

        // stricter_of on incomparable input kinds yields ContractConflict.
        let list_c = FreshnessContract::at_least(list_frontier("rev", req_a, 1));
        prop_assert_eq!(
            ca.stricter_of(&list_c),
            Err(ContractConflict {
                input: InputId::new("rev"),
            })
        );
    }

    #[test]
    fn prop_revocation_freshness_namespace_contracts_fallback(
        ns in "[a-z][a-z0-9_-]{2,12}",
        default_age in 50u64..1_000u64,
        declared_age in 1u64..49u64,
        now in 10_000u64..50_000u64,
    ) {
        let mut table = NamespaceContracts::with_default(FreshnessContract::max_age(default_age));
        prop_assert_eq!(table.declared_count(), 0);
        prop_assert!(!table.is_declared(&ns));
        prop_assert_eq!(table.contract_for(&ns), table.default_contract());

        // Age between declared_age and default_age passes default, fails declared.
        let mid_pos = PolicyPosition::confirmed(Frontier::new(), now - declared_age - 1);
        prop_assert!(table.decide(&ns, &mid_pos, now).is_served());

        let prev = table.declare(ns.clone(), FreshnessContract::max_age(declared_age));
        prop_assert_eq!(prev, None);
        prop_assert_eq!(table.declared_count(), 1);
        prop_assert!(table.is_declared(&ns));
        prop_assert!(table.decide(&ns, &mid_pos, now).is_refused());

        // Undeclaring restores default fallback.
        let removed = table.undeclare(&ns);
        prop_assert!(removed.is_some());
        prop_assert_eq!(table.declared_count(), 0);
        prop_assert!(table.decide(&ns, &mid_pos, now).is_served());
    }

    #[test]
    fn prop_world_memory_budget_charge_release_and_bps(
        limit in 100u64..1_000_000u64,
        first_ratio in 1u64..=100u64,
        over_delta in 1u64..10_000u64,
        release_bytes in 0u64..2_000_000u64,
    ) {
        let first = ((limit * first_ratio) / 100).max(1);
        let mut budget = WorldMemoryBudget::new(limit);

        prop_assert_eq!(budget.limit_bytes(), limit);
        prop_assert_eq!(budget.charged_bytes(), 0);
        prop_assert_eq!(budget.remaining_bytes(), limit);
        prop_assert_eq!(budget.utilization_bps(), 0);
        prop_assert!(!budget.has_refusals());

        prop_assert_eq!(budget.try_charge(first), Ok(()));
        prop_assert_eq!(budget.charged_bytes(), first);
        prop_assert_eq!(budget.high_water_bytes(), first);
        prop_assert_eq!(budget.remaining_bytes(), limit - first);
        prop_assert!(budget.utilization_bps() <= 10_000);
        prop_assert!(budget.high_water_bps() <= 10_000);

        // Exceeding remaining limit is refused atomically.
        let too_much = (limit - first).saturating_add(over_delta);
        let res = budget.try_charge(too_much);
        prop_assert_eq!(
            res,
            Err(WorldMemoryBudgetRefusal {
                limit_bytes: limit,
                charged_bytes: first,
                requested_bytes: too_much,
            })
        );
        if let Err(refusal) = res {
            prop_assert_eq!(refusal.deficit_bytes(), over_delta);
        }
        prop_assert_eq!(budget.charged_bytes(), first);
        prop_assert_eq!(budget.refusal_count(), 1);
        prop_assert!(budget.has_refusals());

        // Release saturates at 0 and never lowers high_water_bytes.
        budget.release(release_bytes);
        prop_assert_eq!(budget.charged_bytes(), first.saturating_sub(release_bytes));
        prop_assert_eq!(budget.high_water_bytes(), first);
        prop_assert!(budget.utilization_bps() <= budget.high_water_bps());
    }

    #[test]
    fn prop_world_execution_profile_validation_and_clamping(
        req_fuel in 1u64..50_000_000u64,
        req_wasm_mem in 65_536u64..64_000_000u64,
        req_wasm_msg in 1u64..8_000_000u64,
        req_native_mem in 16_777_216u64..512_000_000u64,
        req_native_cpu in 1u64..60u64,
        req_deadline_ms in 1u64..60_000u64,
        req_total_mem in 1u64..128_000_000u64,
    ) {
        let mut hard = RuntimeLimits::default();
        hard.guest_burn_concurrency = 7;
        hard.guest_burn_per_account_concurrency = 3;

        let profile = WorldExecutionProfile {
            wasm_fuel: Some(req_fuel),
            wasm_memory_bytes: Some(req_wasm_mem),
            wasm_message_bytes: Some(req_wasm_msg),
            native_memory_bytes: Some(req_native_mem),
            native_cpu_seconds: Some(req_native_cpu),
            native_call_deadline_ms: Some(req_deadline_ms),
            total_memory_bytes: Some(req_total_mem),
        };
        prop_assert!(profile.validate().is_ok());

        let resolved = profile.resolve(hard);
        prop_assert!(resolved.is_ok());
        if let Ok(eff) = resolved {
            prop_assert!(eff.total_memory_bytes <= hard.total_memory_bytes);
            prop_assert!(eff.native.memory_bytes <= hard.native.memory_bytes);
            prop_assert!(eff.native.cpu_seconds <= hard.native.cpu_seconds);
            prop_assert!(eff.native.call_deadline <= hard.native.call_deadline);
            prop_assert_eq!(eff.guest_burn_concurrency, hard.guest_burn_concurrency);
            prop_assert_eq!(
                eff.guest_burn_per_account_concurrency,
                hard.guest_burn_per_account_concurrency
            );
            #[cfg(feature = "sandbox")]
            {
                prop_assert_eq!(eff.sandbox.module_bytes, hard.sandbox.module_bytes);
                prop_assert!(eff.sandbox.fuel <= hard.sandbox.fuel);
                prop_assert!(eff.sandbox.memory_bytes <= hard.sandbox.memory_bytes);
                prop_assert!(eff.sandbox.message_bytes <= hard.sandbox.message_bytes);
            }
        }

        // Below-floor and zero bounds are always refused by validate().
        let bad_zero_fuel = WorldExecutionProfile {
            wasm_fuel: Some(0),
            ..WorldExecutionProfile::default()
        };
        prop_assert!(bad_zero_fuel.validate().is_err());

        let bad_wasm_mem = WorldExecutionProfile {
            wasm_memory_bytes: Some(65_535),
            ..WorldExecutionProfile::default()
        };
        prop_assert!(bad_wasm_mem.validate().is_err());

        let bad_native_mem = WorldExecutionProfile {
            native_memory_bytes: Some(16_777_215),
            ..WorldExecutionProfile::default()
        };
        prop_assert!(bad_native_mem.validate().is_err());
    }

    #[test]
    fn prop_runtime_limits_from_args_and_journal_entry_charge(
        fuel in 1u64..100_000_000u64,
        mem_mib in 1u64..=2048u64,
        msg_kib in 1u64..=1024u64,
        native_mem_mib in 16u64..=65_536u64,
        native_cpu in 1u64..300u64,
        deadline_ms in 1u64..60_000u64,
        total_mem_mib in 1u64..=65_536u64,
        entry_len in 0usize..1_000_000usize,
    ) {
        let valid_args = TestLimitArgs {
            fuel,
            memory_mib: mem_mib,
            message_kib: msg_kib,
            native_memory_mib: native_mem_mib,
            native_cpu_secs: native_cpu,
            native_deadline_ms: deadline_ms,
            total_memory_mib: total_mem_mib,
            guest_burn_concurrency: 4,
            guest_burn_per_account: 2,
        };
        let parsed = RuntimeLimits::from_args(&valid_args);
        prop_assert!(parsed.is_ok());
        if let Ok(lim) = parsed {
            prop_assert_eq!(lim.native.cpu_seconds, native_cpu);
            prop_assert_eq!(lim.native.call_deadline, Duration::from_millis(deadline_ms));
            prop_assert_eq!(lim.total_memory_bytes, total_mem_mib * 1024 * 1024);
            prop_assert_eq!(lim.guest_burn_concurrency, 4);
            prop_assert_eq!(lim.guest_burn_per_account_concurrency, 2);
        }

        // Out-of-range args fail validation.
        let mut bad_mem = valid_args;
        bad_mem.memory_mib = 2049;
        prop_assert!(RuntimeLimits::from_args(&bad_mem).is_err());

        let mut bad_native = valid_args;
        bad_native.native_memory_mib = 15;
        prop_assert!(RuntimeLimits::from_args(&bad_native).is_err());

        // journal_entry_charge adds fixed overhead without overflow.
        let charge = journal_entry_charge(entry_len);
        prop_assert_eq!(
            charge,
            u64::try_from(entry_len)
                .unwrap_or(u64::MAX)
                .saturating_add(JOURNAL_ENTRY_OVERHEAD_BYTES)
        );
    }

    #[test]
    fn prop_cap_notice_side_grouping_and_honesty_line(
        world_name in "[a-z][a-z0-9-]{2,14}",
        grant_on_use in any::<bool>(),
        load_bearing in any::<bool>(),
    ) {
        let policy = if grant_on_use { "grant-on-use" } else { "deny" };
        prop_assert_eq!(
            honesty_line_for_policy(policy),
            grant_on_use.then_some(GRANT_ON_USE_HONESTY_LINE)
        );

        let client_class = PROVIDER_REGISTRY.class_for_name(CLIENT_FILE_READ_NAME).id;
        let host_class = PROVIDER_REGISTRY.class_for_name("http.fetch").id;

        let mut declared = BTreeSet::new();
        declared.insert(CLIENT_FILE_READ_NAME.to_owned());
        declared.insert(String::from("http.fetch"));

        let optional = BTreeSet::new();
        let mut lb = BTreeSet::new();
        if load_bearing {
            lb.insert(client_class);
        }

        let diff = CapDiff {
            new_classes: vec![client_class.to_owned(), host_class.to_owned()],
        };
        let notice = notice_for_diff(
            &world_name,
            &PROVIDER_REGISTRY,
            &declared,
            &optional,
            &lb,
            &diff,
            &[],
            policy,
        );

        prop_assert!(notice.should_prompt());
        prop_assert_eq!(notice.grant_on_use, grant_on_use);
        prop_assert!(!notice.uncomputable);
        prop_assert_eq!(notice.client_side.len(), 1);
        prop_assert_eq!(notice.server_side.len(), 1);
        prop_assert!(notice.client_side[0].deniable);
        prop_assert_eq!(notice.client_side[0].load_bearing, load_bearing);
        prop_assert!(!notice.server_side[0].deniable);

        let deniable = notice.deniable_classes();
        prop_assert!(deniable.contains(client_class));
        prop_assert!(!deniable.contains(host_class));

        // Fail-closed uncomputable notice always prompts with one load-bearing client line.
        let uncomp = uncomputable_notice(&world_name, policy);
        prop_assert!(uncomp.should_prompt());
        prop_assert!(uncomp.uncomputable);
        prop_assert_eq!(uncomp.client_side.len(), 1);
        prop_assert!(uncomp.server_side.is_empty());
        prop_assert!(uncomp.client_side[0].deniable);
        prop_assert!(uncomp.client_side[0].load_bearing);
    }

    #[test]
    fn prop_cap_notice_apply_choice_and_load_bearing_refusal(
        choice_idx in 0u8..3u8,
        deny_client in any::<bool>(),
        deny_server in any::<bool>(),
        load_bearing in any::<bool>(),
    ) {
        let client_class = PROVIDER_REGISTRY.class_for_name(CLIENT_FILE_READ_NAME).id;
        let host_class = PROVIDER_REGISTRY.class_for_name("http.fetch").id;

        let mut declared = BTreeSet::new();
        declared.insert(CLIENT_FILE_READ_NAME.to_owned());
        declared.insert(String::from("http.fetch"));

        let mut lb = BTreeSet::new();
        if load_bearing {
            lb.insert(client_class);
        }

        let diff = CapDiff {
            new_classes: vec![client_class.to_owned(), host_class.to_owned()],
        };
        let notice = notice_for_diff(
            "world-choice",
            &PROVIDER_REGISTRY,
            &declared,
            &BTreeSet::new(),
            &lb,
            &diff,
            &[],
            "deny",
        );

        let mut new_set = BTreeSet::new();
        new_set.insert(client_class.to_owned());
        new_set.insert(host_class.to_owned());

        let mut denied = BTreeSet::new();
        if deny_client {
            denied.insert(client_class);
        }
        if deny_server {
            denied.insert(host_class);
        }

        let choice = match choice_idx {
            0 => NoticeChoice::DontConnect,
            1 => NoticeChoice::ConnectOnce,
            _ => NoticeChoice::ConnectAndRemember,
        };
        let applied = apply_choice(choice, &notice, &new_set, &denied);

        match choice {
            NoticeChoice::DontConnect => {
                prop_assert!(!applied.connects);
                prop_assert_eq!(applied.remembered, None);
                prop_assert!(!applied.load_bearing_refusal);
            }
            NoticeChoice::ConnectOnce | NoticeChoice::ConnectAndRemember => {
                if load_bearing && deny_client {
                    prop_assert!(!applied.connects);
                    prop_assert_eq!(applied.remembered, None);
                    prop_assert!(applied.load_bearing_refusal);
                } else {
                    prop_assert!(applied.connects);
                    prop_assert!(!applied.load_bearing_refusal);
                    if choice == NoticeChoice::ConnectOnce {
                        prop_assert_eq!(applied.remembered, None);
                    } else if let Some(rem) = applied.remembered {
                        // Server-side denial is ignored; client-side denial removes client_class.
                        prop_assert!(rem.contains(host_class));
                        prop_assert_eq!(rem.contains(client_class), !deny_client);
                    } else {
                        prop_assert!(false, "ConnectAndRemember must populate remembered set");
                    }
                }
            }
        }
    }

    #[test]
    fn prop_xmod_revocation_freshness_world_limits_and_cap_notice_bridge(
        now in 20_000u64..100_000u64,
        max_age in 10u64..1_000u64,
        age in 0u64..2_000u64,
        req_mem in 16_384u64..2_000_000u64,
        notice_payload_len in 64usize..4_096usize,
        deny_client in any::<bool>(),
    ) {
        // 1. Check revocation freshness for the world's namespace.
        let mut contracts = NamespaceContracts::new();
        let _ = contracts.declare("world-ns", FreshnessContract::max_age(max_age));
        let pos = PolicyPosition::confirmed(rel_frontier("revocations", 7), now - age.min(now));
        let freshness = contracts.decide("world-ns", &pos, now);
        let fresh_ok = age.min(now) <= max_age;
        prop_assert_eq!(freshness.is_served(), fresh_ok);

        // 2. Resolve world memory budget and charge base + notice entry overhead.
        let profile = WorldExecutionProfile {
            total_memory_bytes: Some(req_mem),
            ..WorldExecutionProfile::default()
        };
        let resolved = profile.resolve(RuntimeLimits::default());
        prop_assert!(resolved.is_ok());
        let mut mem_ok = false;
        if let Ok(limits) = resolved {
            let mut mem_budget = WorldMemoryBudget::new(limits.total_memory_bytes);
            let total_charge = WORLD_MEMORY_BASE_BYTES
                .saturating_add(journal_entry_charge(notice_payload_len));
            mem_ok = mem_budget.try_charge(total_charge).is_ok();
            prop_assert!(mem_budget.charged_bytes() <= mem_budget.limit_bytes());
        }

        // 3. Build and apply the capability-change notice when admitted.
        let client_class = PROVIDER_REGISTRY.class_for_name(CLIENT_FILE_READ_NAME).id;
        let mut declared = BTreeSet::new();
        declared.insert(CLIENT_FILE_READ_NAME.to_owned());
        let diff = CapDiff {
            new_classes: vec![client_class.to_owned()],
        };
        let notice = notice_for_diff(
            "world-ns",
            &PROVIDER_REGISTRY,
            &declared,
            &BTreeSet::new(),
            &BTreeSet::new(),
            &diff,
            &[],
            "deny",
        );

        let mut denied = BTreeSet::new();
        if deny_client {
            denied.insert(client_class);
        }
        let mut new_set = BTreeSet::new();
        new_set.insert(client_class.to_owned());

        let applied = apply_choice(NoticeChoice::ConnectAndRemember, &notice, &new_set, &denied);
        if fresh_ok && mem_ok {
            prop_assert!(applied.connects);
            if let Some(rem) = applied.remembered {
                prop_assert_eq!(rem.contains(client_class), !deny_client);
            }
        }
    }
}
