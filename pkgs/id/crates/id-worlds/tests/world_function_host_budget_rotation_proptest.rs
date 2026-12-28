//! Property-based tests for `id_worlds::world_function_host` budgets, rotation, and checkpoint invariants (#20785).
#![cfg(feature = "sandbox-exec")]

use id_caps::world_limits::SandboxLimits;
use id_worlds::world_function_host::{
    CallOutcome, FunctionHost, FunctionInvocation, FunctionTickError, GUEST_CALLS_PER_CALL,
    TickBudget,
};
use proptest::prelude::*;

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_]{0,11}"
}

proptest! {
    #[test]
    fn tick_budget_serde_round_trip_and_unbounded_default(
        world in any::<u64>(),
        per_function in any::<u64>(),
    ) {
        let budget = TickBudget { world, per_function };
        let encoded = serde_json::to_string(&budget)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        let decoded: TickBudget = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        prop_assert_eq!(decoded, budget);
        prop_assert_eq!(TickBudget::default(), TickBudget::UNBOUNDED);
    }

    #[test]
    fn call_allowance_saturates_without_overflow(fuel in any::<u64>()) {
        let limits = SandboxLimits {
            fuel,
            ..SandboxLimits::default()
        };
        let host = FunctionHost::new(limits);
        prop_assert_eq!(
            host.call_allowance(),
            fuel.saturating_mul(GUEST_CALLS_PER_CALL)
        );
    }

    #[test]
    fn per_function_budget_override_clear_and_checkpoint_round_trip(
        world_budget in any::<u64>(),
        shared_per_fn in any::<u64>(),
        override_budget in any::<u64>(),
        user in ident_strategy(),
        fn_a in ident_strategy(),
        fn_b in ident_strategy(),
    ) {
        prop_assume!(fn_a != fn_b);

        let mut host = FunctionHost::new(SandboxLimits::default());
        let budget = TickBudget {
            world: world_budget,
            per_function: shared_per_fn,
        };
        host.set_tick_budget(budget);
        prop_assert_eq!(host.tick_budget(), budget);
        prop_assert_eq!(host.function_budget(&user, &fn_a), shared_per_fn);
        prop_assert_eq!(host.function_budget(&user, &fn_b), shared_per_fn);

        // Override only fn_a; fn_b retains shared default
        host.set_function_budget(&user, &fn_a, Some(override_budget));
        prop_assert_eq!(host.function_budget(&user, &fn_a), override_budget);
        prop_assert_eq!(host.function_budget(&user, &fn_b), shared_per_fn);

        // Checkpoint round-trip preserves both tick_budget and per-binding override
        let checkpoint = host.checkpoint();
        let restored = FunctionHost::from_checkpoint(SandboxLimits::default(), checkpoint, |_| None)
            .map_err(|err| TestCaseError::fail(format!("from_checkpoint failed: {err}")))?;
        prop_assert_eq!(restored.tick_budget(), budget);
        prop_assert_eq!(restored.function_budget(&user, &fn_a), override_budget);
        prop_assert_eq!(restored.function_budget(&user, &fn_b), shared_per_fn);

        // Clearing fn_a override restores shared per_function budget
        host.set_function_budget(&user, &fn_a, None);
        prop_assert_eq!(host.function_budget(&user, &fn_a), shared_per_fn);
    }

    #[test]
    fn run_tick_rotates_sorted_bindings_deterministically_and_ignores_input_order(
        tick_id in any::<u64>(),
        bindings in prop::collection::btree_set((ident_strategy(), ident_strategy()), 1..16),
    ) {
        let mut sorted: Vec<(String, String)> = bindings.into_iter().collect();
        sorted.sort();

        // Build forward and reversed invocation lists
        let forward_invocations: Vec<FunctionInvocation> = sorted
            .iter()
            .map(|(user, name)| FunctionInvocation {
                user: user.clone(),
                name: name.clone(),
                input: Vec::new(),
            })
            .collect();
        let reversed_invocations: Vec<FunctionInvocation> = sorted
            .iter()
            .rev()
            .map(|(user, name)| FunctionInvocation {
                user: user.clone(),
                name: name.clone(),
                input: Vec::new(),
            })
            .collect();

        let mut host_fwd = FunctionHost::new(SandboxLimits::default());
        let mut host_rev = FunctionHost::new(SandboxLimits::default());

        let out_fwd = host_fwd
            .run_tick(tick_id, forward_invocations)
            .map_err(|err| TestCaseError::fail(format!("forward run_tick failed: {err}")))?;
        let out_rev = host_rev
            .run_tick(tick_id, reversed_invocations)
            .map_err(|err| TestCaseError::fail(format!("reversed run_tick failed: {err}")))?;

        // Input order must not affect execution order
        prop_assert_eq!(&out_fwd, &out_rev);
        prop_assert_eq!(host_fwd.world_tick_fuel(), 0);

        // Exact fairness rotation: sorted list rotated left by tick_id % len
        let mut expected_order = sorted;
        let len64 = u64::try_from(expected_order.len())
            .map_err(|err| TestCaseError::fail(format!("len conversion failed: {err}")))?;
        let rot = usize::try_from(tick_id % len64)
            .map_err(|err| TestCaseError::fail(format!("rot conversion failed: {err}")))?;
        expected_order.rotate_left(rot);

        let actual_order: Vec<(String, String)> = out_fwd
            .calls
            .iter()
            .map(|call| (call.user.clone(), call.name.clone()))
            .collect();
        prop_assert_eq!(actual_order, expected_order);
        for call in &out_fwd.calls {
            prop_assert_eq!(&call.outcome, &CallOutcome::NotPublished);
        }
    }

    #[test]
    fn run_tick_rejects_duplicate_bindings(
        tick_id in any::<u64>(),
        user in ident_strategy(),
        name in ident_strategy(),
        other_user in ident_strategy(),
        other_name in ident_strategy(),
    ) {
        prop_assume!((&user, &name) != (&other_user, &other_name));

        let mut host = FunctionHost::new(SandboxLimits::default());
        let res = host.run_tick(
            tick_id,
            vec![
                FunctionInvocation {
                    user: user.clone(),
                    name: name.clone(),
                    input: Vec::new(),
                },
                FunctionInvocation {
                    user: other_user,
                    name: other_name,
                    input: Vec::new(),
                },
                FunctionInvocation {
                    user: user.clone(),
                    name: name.clone(),
                    input: Vec::new(),
                },
            ],
        );
        prop_assert_eq!(res, Err(FunctionTickError::DuplicateBinding { user, name }));
    }
}
