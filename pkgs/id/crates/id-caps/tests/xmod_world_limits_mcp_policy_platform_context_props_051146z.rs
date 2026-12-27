#![forbid(unsafe_code)]
#![allow(missing_docs)]

//! Cross-module property-based tests for `id_caps::world_limits`,
//! `id_caps::mcp_policy`, and `id_caps::platform_context`.
//!
//! Producer batch Run 94 (`051146z`, Refs #20785, Refs #4403).

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use ed25519_dalek::SigningKey;
use id_caps::declaration::ContractVersion;
use id_caps::mcp_policy::{
    AuditOutcome, CeilingLeg, OwnerSummary, Quota, verify_audit_chain,
};
use id_caps::platform_context::{
    CeilingTable, CeilingViolation, ContextError, LibraryManifest, PlatformContext, PlatformTarget,
    check_library,
};
use id_caps::world_limits::{
    JOURNAL_ENTRY_OVERHEAD_BYTES, RuntimeLimits, WorldExecutionProfile, WorldMemoryBudget,
    WorldMemoryBudgetRefusal, journal_entry_charge,
};
use proptest::prelude::*;

const CAP_UNIVERSE: [&str; 6] = [
    "cap.clock",
    "cap.rng",
    "cap.storage",
    "cap.net",
    "cap.audio",
    "cap.gpu",
];

fn cap_subset_from_mask(mask: u8) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    for (idx, name) in CAP_UNIVERSE.iter().enumerate() {
        if (mask & (1_u8 << idx)) != 0 {
            set.insert((*name).to_owned());
        }
    }
    set
}

proptest! {
    #[test]
    fn world_memory_budget_charge_release_and_high_water_invariants(
        limit_bytes in 0_u64..=1_000_000_u64,
        ops in proptest::collection::vec((any::<bool>(), 0_u64..=250_000_u64), 1..40),
    ) {
        let mut budget = WorldMemoryBudget::new(limit_bytes);
        let mut prev_high_water = 0_u64;
        let mut expected_refusals = 0_u64;

        for (is_charge, amount) in ops {
            if is_charge {
                let before = budget.charged_bytes();
                let res = budget.try_charge(amount);
                match before.checked_add(amount) {
                    Some(total) if total <= limit_bytes => {
                        prop_assert_eq!(res, Ok(()));
                        prop_assert_eq!(budget.charged_bytes(), total);
                    }
                    _ => {
                        expected_refusals += 1;
                        let expected_refusal = WorldMemoryBudgetRefusal {
                            limit_bytes,
                            charged_bytes: before,
                            requested_bytes: amount,
                        };
                        prop_assert_eq!(res, Err(expected_refusal));
                        prop_assert_eq!(
                            expected_refusal.deficit_bytes(),
                            before.saturating_add(amount).saturating_sub(limit_bytes)
                        );
                        prop_assert_eq!(budget.charged_bytes(), before);
                    }
                }
            } else {
                let before = budget.charged_bytes();
                budget.release(amount);
                prop_assert_eq!(budget.charged_bytes(), before.saturating_sub(amount));
            }

            prop_assert!(budget.charged_bytes() <= budget.limit_bytes());
            prop_assert!(budget.high_water_bytes() >= budget.charged_bytes());
            prop_assert!(budget.high_water_bytes() >= prev_high_water);
            prev_high_water = budget.high_water_bytes();
            prop_assert_eq!(budget.refusal_count(), expected_refusals);
            prop_assert_eq!(budget.has_refusals(), expected_refusals > 0);
            prop_assert_eq!(
                budget.remaining_bytes(),
                limit_bytes.saturating_sub(budget.charged_bytes())
            );
            prop_assert_eq!(budget.is_at_limit(), budget.charged_bytes() >= limit_bytes);
            prop_assert!(budget.utilization_bps() <= 10_000);
            prop_assert!(budget.high_water_bps() <= 10_000);
        }
    }

    #[test]
    fn world_memory_budget_overflow_charge_refuses_without_mutation(
        limit_bytes in 1_u64..=u64::MAX,
        seed_initial in 1_u64..=1_000_000_u64,
    ) {
        let initial = seed_initial.min(limit_bytes);
        let mut budget = WorldMemoryBudget::new(limit_bytes);
        prop_assert_eq!(budget.try_charge(initial), Ok(()));
        let res = budget.try_charge(u64::MAX);
        prop_assert_eq!(
            res,
            Err(WorldMemoryBudgetRefusal {
                limit_bytes,
                charged_bytes: initial,
                requested_bytes: u64::MAX,
            })
        );
        prop_assert_eq!(budget.charged_bytes(), initial);
        prop_assert_eq!(budget.refusal_count(), 1);
    }

    #[test]
    fn world_execution_profile_validate_and_resolve_never_widens_hard_limits(
        wasm_fuel in proptest::option::of(1_u64..=50_000_000_u64),
        wasm_memory_bytes in proptest::option::of((64 * 1024_u64)..=(64 * 1024 * 1024_u64)),
        wasm_message_bytes in proptest::option::of(1_u64..=(4 * 1024 * 1024_u64)),
        native_memory_bytes in proptest::option::of((16 * 1024 * 1024_u64)..=(512 * 1024 * 1024_u64)),
        native_cpu_seconds in proptest::option::of(1_u64..=120_u64),
        native_call_deadline_ms in proptest::option::of(1_u64..=60_000_u64),
        total_memory_bytes in proptest::option::of(1_u64..=(256 * 1024 * 1024_u64)),
        burn_conc in 0_usize..=16_usize,
        per_acct_conc in 0_usize..=8_usize,
    ) {
        let mut hard = RuntimeLimits::default();
        hard.guest_burn_concurrency = burn_conc;
        hard.guest_burn_per_account_concurrency = per_acct_conc;

        let profile = WorldExecutionProfile {
            wasm_fuel,
            wasm_memory_bytes,
            wasm_message_bytes,
            native_memory_bytes,
            native_cpu_seconds,
            native_call_deadline_ms,
            total_memory_bytes,
        };
        prop_assert!(profile.validate().is_ok());

        let resolved = profile.resolve(hard);
        prop_assert!(resolved.is_ok());
        if let Ok(limits) = resolved {
            prop_assert!(limits.total_memory_bytes <= hard.total_memory_bytes);
            prop_assert!(limits.native.memory_bytes <= hard.native.memory_bytes);
            prop_assert!(limits.native.cpu_seconds <= hard.native.cpu_seconds);
            prop_assert!(limits.native.call_deadline <= hard.native.call_deadline);
            prop_assert_eq!(limits.guest_burn_concurrency, hard.guest_burn_concurrency);
            prop_assert_eq!(
                limits.guest_burn_per_account_concurrency,
                hard.guest_burn_per_account_concurrency
            );
            if let Some(ms) = native_call_deadline_ms {
                prop_assert_eq!(
                    limits.native.call_deadline,
                    Duration::from_millis(ms).min(hard.native.call_deadline)
                );
            }
            #[cfg(feature = "sandbox")]
            {
                prop_assert_eq!(limits.sandbox.module_bytes, hard.sandbox.module_bytes);
                prop_assert!(limits.sandbox.fuel <= hard.sandbox.fuel);
                prop_assert!(limits.sandbox.memory_bytes <= hard.sandbox.memory_bytes);
                prop_assert!(limits.sandbox.message_bytes <= hard.sandbox.message_bytes);
            }
        }

        let mut bad_fuel = profile;
        bad_fuel.wasm_fuel = Some(0);
        prop_assert!(bad_fuel.validate().is_err());
        prop_assert!(bad_fuel.resolve(hard).is_err());

        let mut bad_wasm_mem = profile;
        bad_wasm_mem.wasm_memory_bytes = Some(64 * 1024 - 1);
        prop_assert!(bad_wasm_mem.validate().is_err());

        let mut bad_native_mem = profile;
        bad_native_mem.native_memory_bytes = Some(16 * 1024 * 1024 - 1);
        prop_assert!(bad_native_mem.validate().is_err());

        let mut bad_total = profile;
        bad_total.total_memory_bytes = Some(0);
        prop_assert!(bad_total.validate().is_err());
    }

    #[test]
    fn journal_entry_charge_monotonic_and_saturating(
        a in any::<usize>(),
        b in any::<usize>(),
    ) {
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        let c_lo = journal_entry_charge(lo);
        let c_hi = journal_entry_charge(hi);
        prop_assert!(c_lo >= JOURNAL_ENTRY_OVERHEAD_BYTES);
        prop_assert!(c_lo <= c_hi);
        prop_assert_eq!(journal_entry_charge(usize::MAX), u64::MAX);
    }

    #[test]
    fn mcp_policy_ceiling_leg_display_from_detail_roundtrip(
        ident in "[a-z][a-z0-9._-]{0,24}",
    ) {
        let legs = [
            CeilingLeg::Tool(ident.clone()),
            CeilingLeg::World(ident.clone()),
            CeilingLeg::ObjectClass(ident.clone()),
            CeilingLeg::ClassNotEstablished,
            CeilingLeg::Program(ident.clone()),
            CeilingLeg::NoProgram,
        ];
        for leg in legs {
            let rendered = format!("{leg}");
            prop_assert_eq!(CeilingLeg::from_detail(&rendered), Some(leg));
        }
        let bogus = format!("unrecognized refusal: {ident}");
        prop_assert_eq!(CeilingLeg::from_detail(&bogus), None);
    }

    #[test]
    fn mcp_policy_audit_outcome_refusal_code_and_serde_roundtrip(
        detail in "[a-zA-Z0-9 _.-]{1,24}",
        token in any::<u64>(),
        current in any::<u64>(),
        limit in 1_u64..=1000_u64,
        window_secs in 1_u64..=3600_u64,
    ) {
        let cases = [
            (AuditOutcome::Executed, None),
            (AuditOutcome::RefusedCeiling { detail: detail.clone() }, Some("ceiling")),
            (AuditOutcome::RefusedQuota { axis: "frames".to_owned() }, Some("quota")),
            (AuditOutcome::RefusedParked, Some("parked")),
            (AuditOutcome::RefusedStaleInput { token, current }, Some("stale_input")),
            (
                AuditOutcome::RefusedRateLimit {
                    tool: detail.clone(),
                    limit,
                    window_secs,
                },
                Some("rate_limited"),
            ),
            (AuditOutcome::RefusedBridge { detail }, Some("bridge")),
        ];
        for (outcome, expected_code) in cases {
            prop_assert_eq!(outcome.refusal_code(), expected_code);
            let json = serde_json::to_string(&outcome);
            prop_assert!(json.is_ok());
            if let Ok(serialized) = json {
                let decoded: Result<AuditOutcome, _> = serde_json::from_str(&serialized);
                prop_assert!(decoded.is_ok());
                if let Ok(roundtripped) = decoded {
                    prop_assert_eq!(roundtripped, outcome);
                }
            }
        }
    }

    #[test]
    fn mcp_policy_verify_audit_chain_empty_and_owner_summary_render(
        key_bytes in any::<[u8; 32]>(),
        agent_label in "[a-z]{3,12}",
        world in "[a-z0-9-]{3,12}",
        executed in 0_u64..=500_u64,
        refusals in 0_u64..=500_u64,
        frames in 0_u64..=500_u64,
        tool_calls in 0_u64..=500_u64,
        program_invocations in 0_u64..=500_u64,
        parked in any::<bool>(),
    ) {
        let signing_key = SigningKey::from_bytes(&key_bytes);
        let verifying_key = signing_key.verifying_key();
        prop_assert_eq!(verify_audit_chain(&[], &verifying_key), Ok(()));

        let summary = OwnerSummary {
            agent_label: agent_label.clone(),
            owner: "drew".to_owned(),
            world: world.clone(),
            actions: executed + refusals,
            executed,
            refusals,
            refusals_by_code: BTreeMap::new(),
            spend: Quota {
                frames,
                tool_calls,
                program_invocations,
            },
            parked,
        };
        let rendered = summary.render();
        prop_assert!(rendered.contains(&agent_label));
        prop_assert!(rendered.contains(&world));
        prop_assert_eq!(
            rendered.contains("It is parked, quota exhausted."),
            parked
        );
    }

    #[test]
    fn platform_context_grant_enforces_exact_ceiling_subset(
        ceiling_mask in 0_u8..64_u8,
        req_mask in 0_u8..64_u8,
        major in 1_u32..=10_u32,
        minor in 0_u32..=20_u32,
    ) {
        let ceiling = cap_subset_from_mask(ceiling_mask);
        let requested = cap_subset_from_mask(req_mask);
        let target = PlatformTarget::new("web", ContractVersion { major, minor });

        let mut table = CeilingTable::new();
        table.set(target.clone(), ceiling.iter().cloned());

        let expected_missing: BTreeSet<String> = requested.difference(&ceiling).cloned().collect();
        let res = PlatformContext::grant(&table, target.clone(), requested.iter().cloned());
        if expected_missing.is_empty() {
            prop_assert!(res.is_ok());
            if let Ok(ctx) = res {
                prop_assert_eq!(ctx.target(), &target);
                prop_assert_eq!(ctx.granted(), &requested);
            }
        } else {
            prop_assert!(matches!(res, Err(ContextError::Ceiling(_))));
            if let Err(ContextError::Ceiling(violations)) = res {
                let reported: BTreeSet<String> = violations
                    .into_iter()
                    .filter_map(|v| match v {
                        CeilingViolation::AboveCeiling { capability, .. } => Some(capability),
                        CeilingViolation::UnknownTarget(_) => None,
                    })
                    .collect();
                prop_assert_eq!(reported, expected_missing);
            }
        }

        let unknown = PlatformTarget::new("unknown-os", ContractVersion { major, minor });
        prop_assert_eq!(
            PlatformContext::grant(&table, unknown.clone(), requested),
            Err(ContextError::Ceiling(vec![CeilingViolation::UnknownTarget(unknown)]))
        );
    }

    #[test]
    fn platform_context_narrow_never_widens_and_require_matches_granted(
        granted_mask in 0_u8..64_u8,
        narrow_mask in 0_u8..64_u8,
    ) {
        let granted = cap_subset_from_mask(granted_mask);
        let narrow_req = cap_subset_from_mask(narrow_mask);
        let target = PlatformTarget::new("native", ContractVersion { major: 1, minor: 0 });

        let mut table = CeilingTable::new();
        table.set(target.clone(), CAP_UNIVERSE.iter().copied());

        let ctx_res = PlatformContext::grant(&table, target.clone(), granted.iter().cloned());
        prop_assert!(ctx_res.is_ok());
        if let Ok(ctx) = ctx_res {
            for cap in CAP_UNIVERSE {
                if granted.contains(cap) {
                    prop_assert_eq!(ctx.require(cap), Ok(()));
                } else {
                    prop_assert_eq!(
                        ctx.require(cap),
                        Err(ContextError::NotGranted(cap.to_owned()))
                    );
                }
            }

            let narrowed = ctx.narrow(narrow_req.iter().cloned());
            if narrow_req.is_subset(&granted) {
                prop_assert!(narrowed.is_ok());
                if let Ok(child) = narrowed {
                    prop_assert_eq!(child.target(), &target);
                    prop_assert_eq!(child.granted(), &narrow_req);
                }
            } else {
                prop_assert!(matches!(narrowed, Err(ContextError::Widening(_))));
                if let Err(ContextError::Widening(bad_cap)) = narrowed {
                    prop_assert!(narrow_req.contains(&bad_cap));
                    prop_assert!(!granted.contains(&bad_cap));
                }
            }
        }
    }

    #[test]
    fn platform_context_check_library_multi_target_preserves_target_order(
        c1_mask in 0_u8..64_u8,
        c2_mask in 0_u8..64_u8,
        req_mask in 0_u8..64_u8,
    ) {
        let t1 = PlatformTarget::new("alpha", ContractVersion { major: 1, minor: 0 });
        let t2 = PlatformTarget::new("beta", ContractVersion { major: 2, minor: 1 });
        let t3 = PlatformTarget::new("gamma", ContractVersion { major: 3, minor: 0 });

        let mut table = CeilingTable::new();
        let c1 = cap_subset_from_mask(c1_mask);
        let c2 = cap_subset_from_mask(c2_mask);
        table.set(t1.clone(), c1.iter().cloned());
        table.set(t2.clone(), c2.iter().cloned());

        let requires = cap_subset_from_mask(req_mask);
        let manifest = LibraryManifest {
            name: "pure-lib".to_owned(),
            requires: requires.clone(),
            targets: vec![t1.clone(), t3.clone(), t2.clone()],
        };

        let violations = check_library(&manifest, &table);
        let expected_c1 = requires.difference(&c1).count();
        let expected_c2 = requires.difference(&c2).count();
        prop_assert_eq!(violations.len(), expected_c1 + 1 + expected_c2);
        prop_assert_eq!(&violations[expected_c1], &CeilingViolation::UnknownTarget(t3));

        // When targeting only known targets whose ceilings cover all requirements, violations is empty.
        let known_only = LibraryManifest {
            name: "pure-lib".to_owned(),
            requires: c1.intersection(&c2).cloned().collect(),
            targets: vec![t1, t2],
        };
        prop_assert!(check_library(&known_only, &table).is_empty());
    }
}
