//! Property-based tests for `instance_pool::lan_host` and `world_function_host`
//! (`id-worlds` audit wave 45, Refs #20785).

use id_core::connectivity::ConnectionPathKind;
use id_worlds::instance_pool::InstancePoolConfig;
use id_worlds::instance_pool::lan_host::{LanGameHostController, LanHostError};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,20}"
}

proptest! {
    #[test]
    fn lan_host_controller_unknown_instance_fails_closed(
        node_id in arb_ident(),
        instance_id in arb_ident(),
        rtt_ms in prop::option::of(0u64..5_000),
        now_ms in 0u64..10_000_000,
    ) {
        let mut ctrl = LanGameHostController::new(node_id, InstancePoolConfig::default());
        prop_assert!(ctrl.hosted_game(&instance_id).is_none());
        prop_assert!(ctrl.hosted_games().is_empty());

        let err = match ctrl.observe_instance_path(
                &instance_id,
                ConnectionPathKind::LanDirect,
                rtt_ms,
                None,
                now_ms,
            ) {
            Err(err) => err,
            Ok(_) => return Err(TestCaseError::fail("unhosted instance must fail closed")),
        };
        prop_assert_eq!(err.clone(), LanHostError::HostedInstanceNotFound(instance_id.clone()));
        prop_assert!(err.to_string().contains(&instance_id));
    }

    #[test]
    fn lan_host_controller_seq_override_preserves_empty_host_state(
        node_id in arb_ident(),
        seq in 0u64..100_000,
        probe_id in arb_ident(),
    ) {
        let mut ctrl = LanGameHostController::new(node_id, InstancePoolConfig::default());
        ctrl.set_next_instance_seq(seq);
        prop_assert!(ctrl.hosted_games().is_empty());
        prop_assert!(ctrl.hosted_game(&probe_id).is_none());
    }
}

#[cfg(feature = "sandbox-exec")]
mod function_host_props {
    use id_worlds::sandbox::SandboxLimits;
    use id_worlds::world_function_host::{
        CallOutcome, FunctionHost, GUEST_CALLS_PER_CALL, TickBudget,
    };
    use proptest::prelude::*;
    use proptest::test_runner::TestCaseError;

    fn arb_ident() -> impl Strategy<Value = String> {
        "[a-z][a-z0-9_-]{1,16}"
    }

    proptest! {
        #[test]
        fn tick_budget_serde_and_function_host_budget_accounting(
            world_fuel in 0u64..1_000_000_000,
            per_fn_fuel in 0u64..1_000_000_000,
            override_fuel in 0u64..1_000_000_000,
            user in arb_ident(),
            name in arb_ident(),
        ) {
            prop_assert_eq!(TickBudget::default(), TickBudget::UNBOUNDED);

            let budget = TickBudget {
                world: world_fuel,
                per_function: per_fn_fuel,
            };
            let encoded = serde_json::to_string(&budget)
                .map_err(|err| TestCaseError::fail(format!("serialize TickBudget: {err}")))?;
            let decoded: TickBudget = serde_json::from_str(&encoded)
                .map_err(|err| TestCaseError::fail(format!("deserialize TickBudget: {err}")))?;
            prop_assert_eq!(decoded, budget);

            let limits = SandboxLimits::default();
            let mut host = FunctionHost::new(limits);
            prop_assert_eq!(
                host.call_allowance(),
                limits.fuel.saturating_mul(GUEST_CALLS_PER_CALL)
            );
            prop_assert_eq!(host.world_tick_fuel(), 0);
            prop_assert_eq!(host.tick_fuel(&user, &name), 0);
            prop_assert_eq!(host.boundary_fuel(&user, &name), 0);

            host.set_tick_budget(budget);
            prop_assert_eq!(host.tick_budget(), budget);
            prop_assert_eq!(host.function_budget(&user, &name), per_fn_fuel);

            host.set_function_budget(&user, &name, Some(override_fuel));
            prop_assert_eq!(host.function_budget(&user, &name), override_fuel);

            host.set_function_budget(&user, &name, None);
            prop_assert_eq!(host.function_budget(&user, &name), per_fn_fuel);
        }

        #[test]
        fn function_host_unregistered_call_and_empty_checkpoint(
            user in arb_ident(),
            name in arb_ident(),
            input in prop::collection::vec(any::<u8>(), 0..32),
        ) {
            let mut host = FunctionHost::new(SandboxLimits::default());
            let outcome = host.call(&user, &name, &input);
            prop_assert_eq!(outcome, CallOutcome::NotPublished);
            prop_assert!(host.crashes(&user, &name).is_empty());
            prop_assert!(host.recoveries(&user, &name).is_empty());
            prop_assert!(!host.awaiting_recovery(&user, &name));
            prop_assert!(host.tick().is_empty());

            let ckpt = host.checkpoint();
            prop_assert!(ckpt.bindings.is_empty());
            prop_assert_eq!(ckpt.tick_budget, TickBudget::UNBOUNDED);
        }
    }
}
