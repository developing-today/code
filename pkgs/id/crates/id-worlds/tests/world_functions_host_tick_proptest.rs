//! Property-based tests for `world_functions`, `world_function_host`, and
//! `world_function_tick` (Wave 4 #5 audit, Refs #20785).

#![allow(missing_docs)]

use id_worlds::world::ModuleProvenance;
use id_worlds::world_compile::{
    ActivationRefusal, FunctionArtifact, FunctionBinding, FunctionInterface, FunctionShape,
};
use id_worlds::world_functions::{
    BoundaryOutcome, FunctionRegistry, InstantiateOutcome, RejectionReason, RestoreOutcome, Swap,
};
use proptest::prelude::*;

fn make_interface(name: &str, state_schema: &str) -> FunctionInterface {
    FunctionInterface::new(
        name.to_owned(),
        FunctionShape {
            input: "Str".to_owned(),
            output: "Str".to_owned(),
            state_schema: state_schema.to_owned(),
        },
        vec!["Clock".to_owned()],
    )
}

fn make_artifact(interface: FunctionInterface, tag: u64) -> FunctionArtifact {
    let module = format!("\0asm-mod-{tag:016x}").into_bytes();
    FunctionArtifact {
        function: interface.function().to_owned(),
        module,
        diagnostics: String::new(),
        provenance: ModuleProvenance::Artifact,
        module_hash: format!("blake3-mod-{tag:016x}"),
        interface_hash: interface.interface_hash(),
        interface,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_registry_expectation_versions_monotonic_and_stale_pending_dropped(
        schemas in prop::collection::vec("[a-z0-9_]{1,12}", 2..8),
    ) {
        let mut registry = FunctionRegistry::new();
        let user = "alice";
        let name = "fn_eval";

        for (idx, schema) in schemas.iter().enumerate() {
            let iface = make_interface(name, schema);
            let ver = registry.set_expectation(user, FunctionBinding::expecting(&iface));
            prop_assert_eq!(ver, u64::try_from(idx + 1).unwrap_or(0));
            prop_assert_eq!(registry.expectations(user, name).len(), idx + 1);

            let pending_before = registry.pending(user, name).cloned();
            if idx == 0 {
                let art = make_artifact(iface.clone(), 1);
                let accepted = registry.publish(user, name, &art, InstantiateOutcome::Ready);
                prop_assert!(accepted.is_ok());
                prop_assert!(registry.pending(user, name).is_some());
                prop_assert!(registry.resolve(user, name).is_none());
            } else if let Some(prev_pending) = pending_before {
                if prev_pending.interface_hash != iface.interface_hash() {
                    prop_assert!(registry.pending(user, name).is_none());
                    let last_rej = registry.rejections(user, name).last();
                    prop_assert!(matches!(
                        last_rej.map(|r| &r.reason),
                        Some(RejectionReason::StaleExpectation { .. })
                    ), "assertion failed");
                }
            }
        }
    }

    #[test]
    fn prop_registry_publish_monotonic_versions_and_supersede_bookkeeping(
        steps in prop::collection::vec((0u8..4u8, any::<u64>()), 1..16),
    ) {
        let mut registry = FunctionRegistry::new();
        let user = "bob";
        let name = "fn_step";
        let good_iface = make_interface(name, "state-v1");
        let bad_iface = make_interface(name, "state-v2");
        let wrong_fn_iface = make_interface("other_fn", "state-v1");

        let exp_v = registry.set_expectation(user, FunctionBinding::expecting(&good_iface));
        prop_assert_eq!(exp_v, 1);

        let mut expected_published = 0u64;
        let mut expected_pending: Option<u64> = None;

        for (kind, tag) in steps {
            match kind {
                0 => {
                    let art = make_artifact(good_iface.clone(), tag);
                    let res = registry.publish(user, name, &art, InstantiateOutcome::Ready);
                    let Ok(accepted) = res else {
                        prop_assert!(false, "matching ready publish must succeed");
                        return Ok(());
                    };
                    expected_published += 1;
                    prop_assert_eq!(accepted.version, expected_published);
                    prop_assert_eq!(accepted.superseded, expected_pending);
                    if let Some(old_v) = expected_pending {
                        let last_rej = registry.rejections(user, name).last();
                        prop_assert!(matches!(
                            last_rej,
                            Some(r) if r.version == Some(old_v)
                                && matches!(r.reason, RejectionReason::Superseded { by } if by == expected_published)
                        ), "assertion failed");
                    }
                    expected_pending = Some(expected_published);
                }
                1 => {
                    let art = make_artifact(good_iface.clone(), tag);
                    let res = registry.publish(
                        user,
                        name,
                        &art,
                        InstantiateOutcome::Trapped {
                            message: "trap".to_owned(),
                        },
                    );
                    prop_assert!(matches!(res, Err(RejectionReason::InitTrap { .. })), "assertion failed");
                    let last_rej = registry.rejections(user, name).last();
                    prop_assert!(matches!(last_rej, Some(r) if r.version.is_none()));
                }
                2 => {
                    let art = make_artifact(bad_iface.clone(), tag);
                    let res = registry.publish(user, name, &art, InstantiateOutcome::Ready);
                    prop_assert!(matches!(
                        res,
                        Err(RejectionReason::Refused(ActivationRefusal::InterfaceMismatch { .. }))
                    ), "assertion failed");
                }
                _ => {
                    let art = make_artifact(wrong_fn_iface.clone(), tag);
                    let res = registry.publish(user, name, &art, InstantiateOutcome::Ready);
                    prop_assert!(matches!(
                        res,
                        Err(RejectionReason::Refused(ActivationRefusal::WrongFunction { .. }))
                    ), "assertion failed");
                }
            }
            prop_assert_eq!(
                registry.published(user, name).len(),
                usize::try_from(expected_published).unwrap_or(usize::MAX)
            );
            prop_assert_eq!(registry.pending(user, name).map(|p| p.version), expected_pending);
        }
    }

    #[test]
    fn prop_registry_tick_boundary_restore_fail_preserves_active_and_json_roundtrip(
        restore_flags in prop::collection::vec(any::<bool>(), 1..10),
    ) {
        let mut registry = FunctionRegistry::new();
        let user = "carol";
        let name = "fn_swap";
        let iface = make_interface(name, "state-v1");
        let _ = registry.set_expectation(user, FunctionBinding::expecting(&iface));

        let mut active_ver: Option<u64> = None;
        for (idx, ok_restore) in restore_flags.into_iter().enumerate() {
            let tag = u64::try_from(idx + 1).unwrap_or(1);
            let art = make_artifact(iface.clone(), tag);
            let Ok(accepted) = registry.publish(user, name, &art, InstantiateOutcome::Ready) else {
                prop_assert!(false, "publish must succeed");
                return Ok(());
            };
            let outcome = registry.tick_boundary(user, name, |_swap: Swap<'_>| {
                if ok_restore {
                    RestoreOutcome::Restored
                } else {
                    RestoreOutcome::Failed {
                        message: "corrupt state".to_owned(),
                    }
                }
            });

            if active_ver.is_none() || ok_restore {
                prop_assert_eq!(
                    outcome,
                    BoundaryOutcome::Activated {
                        version: accepted.version,
                        previous: active_ver,
                    }
                );
                active_ver = Some(accepted.version);
            } else {
                prop_assert!(matches!(
                    outcome,
                    BoundaryOutcome::Rejected {
                        version,
                        reason: RejectionReason::RestoreFailed { .. }
                    } if version == accepted.version
                ), "assertion failed");
            }
            prop_assert_eq!(registry.resolve(user, name).map(|v| v.version), active_ver);
            prop_assert!(registry.pending(user, name).is_none());
            prop_assert_eq!(
                registry.tick_boundary(user, name, |_| RestoreOutcome::Restored),
                BoundaryOutcome::NothingPending
            );
        }

        let encoded = serde_json::to_string(&registry);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<FunctionRegistry, _> = serde_json::from_str(&json);
            prop_assert!(decoded.is_ok());
            if let Ok(roundtrip) = decoded {
                prop_assert_eq!(roundtrip, registry);
            }
        }
    }
}

#[cfg(feature = "sandbox-exec")]
mod host_and_tick {
    use std::collections::BTreeSet;

    use id_caps::world_limits::SandboxLimits;
    use id_worlds::world_function_host::{
        CallOutcome, FunctionHost, FunctionInvocation, FunctionTickError, GUEST_CALLS_PER_CALL,
        TickBudget,
    };
    use id_worlds::world_function_tick::{
        BindingRecord, DEFAULT_STRIKE_LIMIT, FunctionTickDriver, OutcomeRow, TickIntent,
    };
    use proptest::prelude::*;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn prop_host_budgets_and_checkpoint_roundtrip(
            world_budget in 1u64..1_000_000u64,
            per_fn_budget in 1u64..500_000u64,
            override_budget in prop::option::of(1u64..250_000u64),
        ) {
            prop_assert_eq!(GUEST_CALLS_PER_CALL, 3);
            let mut host = FunctionHost::new(SandboxLimits::default());
            let budget = TickBudget {
                world: world_budget,
                per_function: per_fn_budget,
            };
            host.set_tick_budget(budget);
            prop_assert_eq!(host.tick_budget(), budget);
            prop_assert_eq!(host.world_tick_fuel(), 0);
            prop_assert_eq!(host.function_budget("alice", "f"), per_fn_budget);

            host.set_function_budget("alice", "f", override_budget);
            prop_assert_eq!(
                host.function_budget("alice", "f"),
                override_budget.unwrap_or(per_fn_budget)
            );
            prop_assert!(!host.awaiting_recovery("alice", "f"));
            prop_assert!(host.crashes("alice", "f").is_empty());
            prop_assert!(host.recoveries("alice", "f").is_empty());

            let cp = host.checkpoint();
            let restored = FunctionHost::from_checkpoint(SandboxLimits::default(), cp, |_| None);
            prop_assert!(restored.is_ok());
            if let Ok(restored_host) = restored {
                prop_assert_eq!(restored_host.tick_budget(), budget);
                prop_assert_eq!(
                    restored_host.function_budget("alice", "f"),
                    override_budget.unwrap_or(per_fn_budget)
                );
            }
        }

        #[test]
        fn prop_host_run_tick_rejects_duplicates_and_rotates_deterministically(
            pairs in prop::collection::btree_set(("[a-z]{1,6}", "[a-z]{1,6}"), 1..8),
            tick_id in any::<u64>(),
        ) {
            let mut host = FunctionHost::new(SandboxLimits::default());
            let mut sorted: Vec<(String, String)> = pairs.into_iter().collect();
            let invocations: Vec<FunctionInvocation> = sorted
                .iter()
                .map(|(u, n)| FunctionInvocation {
                    user: u.clone(),
                    name: n.clone(),
                    input: Vec::new(),
                })
                .collect();

            let outcome = host.run_tick(tick_id, invocations.clone());
            prop_assert!(outcome.is_ok());
            if let Ok(tick_out) = outcome {
                prop_assert_eq!(tick_out.calls.len(), sorted.len());
                let start = usize::try_from(tick_id % u64::try_from(sorted.len()).unwrap_or(1))
                    .unwrap_or(0);
                sorted.rotate_left(start);
                let observed: Vec<(String, String)> = tick_out
                    .calls
                    .iter()
                    .map(|c| (c.user.clone(), c.name.clone()))
                    .collect();
                prop_assert_eq!(observed, sorted);
                for call in &tick_out.calls {
                    prop_assert_eq!(&call.outcome, &CallOutcome::NotPublished);
                }
            }

            if let Some(first) = invocations.first().cloned() {
                let mut dup_list = invocations;
                dup_list.push(first.clone());
                let dup_res = host.run_tick(tick_id, dup_list);
                prop_assert_eq!(
                    dup_res,
                    Err(FunctionTickError::DuplicateBinding {
                        user: first.user,
                        name: first.name,
                    })
                );
            }
        }

        #[test]
        fn prop_tick_driver_bind_step_rotation_and_checkpoint_roundtrip(
            pairs in prop::collection::btree_set(("[a-z]{1,6}", "[a-z]{1,6}"), 1..8),
            strike_limit in 1u32..10u32,
            tick in any::<u64>(),
        ) {
            prop_assert_eq!(DEFAULT_STRIKE_LIMIT, 3);
            let host = FunctionHost::new(SandboxLimits::default());
            let mut driver = FunctionTickDriver::new(host);
            driver.set_strike_limit(strike_limit);

            let ordered: BTreeSet<(String, String)> = pairs;
            for (u, n) in &ordered {
                // resume reports membership even if the binding is already active.
                prop_assert!(!driver.resume(u, n));
                prop_assert_eq!(driver.record(u, n), None);
                driver.bind(u, n);
                prop_assert_eq!(
                    driver.record(u, n),
                    Some(BindingRecord {
                        strikes: 0,
                        suspended: false,
                    })
                );
                prop_assert!(driver.resume(u, n));
                prop_assert_eq!(driver.record(u, n), Some(BindingRecord::default()));
            }

            let log = driver.step(tick, |_u, _n| Vec::new());
            prop_assert_eq!(log.tick, tick);
            prop_assert_eq!(log.bindings.len(), ordered.len());

            let mut expected_order: Vec<(String, String)> = ordered.iter().cloned().collect();
            let start = usize::try_from(tick % u64::try_from(expected_order.len()).unwrap_or(1))
                .unwrap_or(0);
            expected_order.rotate_left(start);
            let actual_order: Vec<(String, String)> = log
                .bindings
                .iter()
                .map(|b| (b.user.clone(), b.name.clone()))
                .collect();
            prop_assert_eq!(actual_order, expected_order);

            for b in &log.bindings {
                prop_assert_eq!(&b.row, &OutcomeRow::NotPublished);
                prop_assert_eq!(&b.intent, &TickIntent::Default);
                prop_assert_eq!(b.strikes, 0);
                prop_assert!(!b.suspended);
            }

            let cp = driver.checkpoint();
            let restored =
                FunctionTickDriver::from_checkpoint(SandboxLimits::default(), cp, |_| None);
            prop_assert!(restored.is_ok());
            if let Ok(restored_driver) = restored {
                for (u, n) in &ordered {
                    prop_assert_eq!(restored_driver.record(u, n), driver.record(u, n));
                }
            }

            for (u, n) in &ordered {
                prop_assert!(driver.unbind(u, n));
                prop_assert!(!driver.resume(u, n));
                prop_assert!(!driver.unbind(u, n));
            }
        }
    }
}
