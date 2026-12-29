//! Cross-module property-based tests for `world_functions`,
//! `world_function_tick`, and `world_function_host`
//! (`id-worlds` audit batch `20261223-213616`).

use id_worlds::world_compile::FunctionBinding;
use id_worlds::world_functions::{BoundaryOutcome, FunctionRegistry, RestoreOutcome};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `FunctionRegistry::set_expectation` assigns strictly increasing version
    /// numbers starting at 1, tracks the latest expectation, and round-trips
    /// cleanly through `serde_json`.
    #[test]
    fn function_registry_expectation_monotonic_versions_and_json_roundtrip(
        user in "user-[a-z0-9]{1,8}",
        func in "fn_[a-z0-9]{1,8}",
        hashes in prop::collection::vec("[a-f0-9]{8,16}", 1..=6),
    ) {
        let mut reg = FunctionRegistry::new();
        for (idx, hash) in hashes.iter().enumerate() {
            let expected_ver = u64::try_from(idx + 1).unwrap_or(1);
            let ver = reg.set_expectation(
                &user,
                FunctionBinding {
                    function: func.clone(),
                    interface_hash: hash.clone(),
                },
            );
            prop_assert_eq!(ver, expected_ver);
        }
        prop_assert_eq!(reg.expectations(&user, &func).len(), hashes.len());
        prop_assert_eq!(
            reg.expectation(&user, &func).map(|e| e.binding.interface_hash.as_str()),
            hashes.last().map(String::as_str)
        );

        let Ok(json) = serde_json::to_string(&reg) else {
            return Err(TestCaseError::fail("failed to serialize FunctionRegistry"));
        };
        let Ok(back) = serde_json::from_str::<FunctionRegistry>(&json) else {
            return Err(TestCaseError::fail("failed to deserialize FunctionRegistry"));
        };
        prop_assert_eq!(back, reg);
    }

    /// Without a pending candidate, `resolve` and `pending` are `None` and
    /// `tick_boundary` returns `BoundaryOutcome::NothingPending` without adding
    /// rejections.
    #[test]
    fn function_registry_tick_boundary_idle_without_pending(
        user in "u-[a-z0-9]{1,8}",
        func in "f-[a-z0-9]{1,8}",
        hash in "[a-f0-9]{16}",
    ) {
        let mut reg = FunctionRegistry::new();
        let _ = reg.set_expectation(
            &user,
            FunctionBinding {
                function: func.clone(),
                interface_hash: hash,
            },
        );
        prop_assert!(reg.resolve(&user, &func).is_none());
        prop_assert!(reg.pending(&user, &func).is_none());
        let outcome = reg.tick_boundary(&user, &func, |_swap| RestoreOutcome::Restored);
        prop_assert_eq!(outcome, BoundaryOutcome::NothingPending);
        prop_assert!(reg.rejections(&user, &func).is_empty());
    }

    /// Distinct users with the same function name maintain completely isolated
    /// expectation histories and version counters.
    #[test]
    fn function_registry_user_isolation(
        func in "shared_[a-z0-9]{1,8}",
        count_a in 1_usize..=5,
        count_b in 1_usize..=5,
    ) {
        let mut reg = FunctionRegistry::new();
        for i in 0..count_a {
            let ver = reg.set_expectation(
                "alice",
                FunctionBinding {
                    function: func.clone(),
                    interface_hash: format!("a-{i:04x}"),
                },
            );
            prop_assert_eq!(ver, u64::try_from(i + 1).unwrap_or(1));
        }
        for i in 0..count_b {
            let ver = reg.set_expectation(
                "bob",
                FunctionBinding {
                    function: func.clone(),
                    interface_hash: format!("b-{i:04x}"),
                },
            );
            prop_assert_eq!(ver, u64::try_from(i + 1).unwrap_or(1));
        }
        prop_assert_eq!(reg.expectations("alice", &func).len(), count_a);
        prop_assert_eq!(reg.expectations("bob", &func).len(), count_b);
    }
}

#[cfg(feature = "sandbox-exec")]
proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `FunctionHost` preserves `TickBudget`, per-function budget overrides,
    /// and serializes its idle checkpoint cleanly through JSON.
    #[test]
    fn function_host_tick_budget_and_checkpoint_roundtrip(
        world_budget in 1_u64..=1_000_000,
        per_fn_budget in 1_u64..=1_000_000,
        override_budget in prop::option::of(1_u64..=500_000),
    ) {
        use id_worlds::sandbox::SandboxLimits;
        use id_worlds::world_function_host::{FunctionHost, FunctionHostCheckpoint, TickBudget};

        let mut host = FunctionHost::new(SandboxLimits::default());
        let budget = TickBudget {
            world: world_budget,
            per_function: per_fn_budget,
        };
        host.set_tick_budget(budget);
        prop_assert_eq!(host.tick_budget(), budget);
        prop_assert_eq!(host.world_tick_fuel(), 0);

        host.set_function_budget("alice", "step", override_budget);
        let expected_fn = override_budget.unwrap_or(per_fn_budget);
        prop_assert_eq!(host.function_budget("alice", "step"), expected_fn);

        let cp = host.checkpoint();
        let Ok(json) = serde_json::to_string(&cp) else {
            return Err(TestCaseError::fail("failed to serialize FunctionHostCheckpoint"));
        };
        let Ok(back) = serde_json::from_str::<FunctionHostCheckpoint>(&json) else {
            return Err(TestCaseError::fail("failed to deserialize FunctionHostCheckpoint"));
        };
        prop_assert_eq!(back, cp);
    }

    /// `FunctionTickDriver` tracks `bind`/`unbind` records and round-trips its
    /// `FunctionTickDriverCheckpoint` through JSON.
    #[test]
    fn function_tick_driver_bind_unbind_and_checkpoint_roundtrip(
        user in "u-[a-z0-9]{1,8}",
        name in "fn-[a-z0-9]{1,8}",
        strike_limit in 1_u32..=10,
    ) {
        use id_worlds::sandbox::SandboxLimits;
        use id_worlds::world_function_host::FunctionHost;
        use id_worlds::world_function_tick::{FunctionTickDriver, FunctionTickDriverCheckpoint};

        let host = FunctionHost::new(SandboxLimits::default());
        let mut driver = FunctionTickDriver::new(host);
        driver.set_strike_limit(strike_limit);
        driver.bind(&user, &name);
        prop_assert!(driver.record(&user, &name).is_some());

        let cp = driver.checkpoint();
        let Ok(json) = serde_json::to_string(&cp) else {
            return Err(TestCaseError::fail("failed to serialize FunctionTickDriverCheckpoint"));
        };
        let Ok(back) = serde_json::from_str::<FunctionTickDriverCheckpoint>(&json) else {
            return Err(TestCaseError::fail("failed to deserialize FunctionTickDriverCheckpoint"));
        };
        prop_assert_eq!(back, cp);

        prop_assert!(driver.unbind(&user, &name));
        prop_assert!(!driver.unbind(&user, &name));
        prop_assert!(driver.record(&user, &name).is_none());
    }
}
