#![allow(missing_docs)]

#[cfg(feature = "sandbox-exec")]
mod world_function_host_props {
    use id_worlds::sandbox::SandboxLimits;
    use id_worlds::world_function_host::{
        BudgetScope, CrashKind, FunctionHost, FunctionHostCheckpoint, GUEST_CALLS_PER_CALL,
        RecoveryOutcome, TickBudget,
    };
    use proptest::prelude::*;

    fn ident() -> impl Strategy<Value = String> {
        "[a-zA-Z0-9._-]{1,32}"
    }

    proptest! {
        #[test]
        fn tick_budget_default_unbounded_and_json_roundtrip(
            world in any::<u64>(),
            per_function in any::<u64>(),
        ) {
            prop_assert_eq!(TickBudget::default(), TickBudget::UNBOUNDED);
            prop_assert_eq!(TickBudget::UNBOUNDED.world, u64::MAX);
            prop_assert_eq!(TickBudget::UNBOUNDED.per_function, u64::MAX);

            let budget = TickBudget {
                world,
                per_function,
            };
            let encoded = serde_json::to_string(&budget);
            prop_assert!(encoded.is_ok());
            if let Ok(json_str) = encoded {
                let decoded: Result<TickBudget, _> = serde_json::from_str(&json_str);
                prop_assert_eq!(decoded.ok(), Some(budget));
            }
        }

        #[test]
        fn crash_kind_and_recovery_outcome_serde_roundtrip(
            is_trap in any::<bool>(),
            restored in any::<bool>(),
            msg in "[a-zA-Z0-9 _:-]{0,64}",
        ) {
            let kind = if is_trap {
                CrashKind::Trap
            } else {
                CrashKind::FuelExhausted
            };
            let kind_json = serde_json::to_string(&kind);
            prop_assert!(kind_json.is_ok());
            if let Ok(s) = kind_json {
                let decoded: Result<CrashKind, _> = serde_json::from_str(&s);
                prop_assert_eq!(decoded.ok(), Some(kind));
            }

            let ok_outcome = RecoveryOutcome::Recovered { restored };
            let ok_json = serde_json::to_string(&ok_outcome);
            prop_assert!(ok_json.is_ok());
            if let Ok(s) = ok_json {
                let decoded: Result<RecoveryOutcome, _> = serde_json::from_str(&s);
                prop_assert_eq!(decoded.ok(), Some(ok_outcome));
            }

            let fail_outcome = RecoveryOutcome::Failed { message: msg };
            let fail_json = serde_json::to_string(&fail_outcome);
            prop_assert!(fail_json.is_ok());
            if let Ok(s) = fail_json {
                let decoded: Result<RecoveryOutcome, _> = serde_json::from_str(&s);
                prop_assert_eq!(decoded.ok(), Some(fail_outcome));
            }

            prop_assert_ne!(BudgetScope::Function, BudgetScope::World);
        }

        #[test]
        fn function_host_budget_allowance_and_empty_slot_invariants(
            fuel in any::<u64>(),
            world_budget in any::<u64>(),
            per_fn_budget in any::<u64>(),
            override_budget in proptest::option::of(any::<u64>()),
            user in ident(),
            name in ident(),
        ) {
            let mut limits = SandboxLimits::default();
            limits.fuel = fuel;
            let mut host = FunctionHost::new(limits);

            prop_assert_eq!(host.limits(), limits);
            prop_assert_eq!(host.tick_budget(), TickBudget::UNBOUNDED);
            prop_assert_eq!(host.world_tick_fuel(), 0);
            prop_assert_eq!(host.call_allowance(), fuel.saturating_mul(GUEST_CALLS_PER_CALL));
            prop_assert!(host.memo_stats().is_none());
            prop_assert_eq!(host.tick_fuel(&user, &name), 0);
            prop_assert_eq!(host.boundary_fuel(&user, &name), 0);
            prop_assert!(host.crashes(&user, &name).is_empty());
            prop_assert!(host.recoveries(&user, &name).is_empty());
            prop_assert!(!host.awaiting_recovery(&user, &name));

            let new_budget = TickBudget {
                world: world_budget,
                per_function: per_fn_budget,
            };
            host.set_tick_budget(new_budget);
            prop_assert_eq!(host.tick_budget(), new_budget);
            prop_assert_eq!(host.function_budget(&user, &name), per_fn_budget);

            host.set_function_budget(&user, &name, override_budget);
            prop_assert_eq!(
                host.function_budget(&user, &name),
                override_budget.unwrap_or(per_fn_budget)
            );
        }

        #[test]
        fn function_host_checkpoint_json_roundtrips_configured_budgets(
            world_budget in any::<u64>(),
            per_fn_budget in any::<u64>(),
            override_budget in proptest::option::of(any::<u64>()),
            user in ident(),
            name in ident(),
        ) {
            let mut host = FunctionHost::new(SandboxLimits::default());
            let budget = TickBudget {
                world: world_budget,
                per_function: per_fn_budget,
            };
            host.set_tick_budget(budget);
            host.set_function_budget(&user, &name, override_budget);

            let ckpt = host.checkpoint();
            prop_assert_eq!(ckpt.tick_budget, budget);
            let encoded = serde_json::to_string(&ckpt);
            prop_assert!(encoded.is_ok());
            if let Ok(json_str) = encoded {
                let decoded: Result<FunctionHostCheckpoint, _> = serde_json::from_str(&json_str);
                prop_assert_eq!(decoded.ok(), Some(ckpt));
            }
        }
    }
}
