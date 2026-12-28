//! Property-based invariant tests for `world_dev` and `world_function_host`.
//!
//! Guards deterministic source snapshot identity, platform header parsing,
//! tick-budget serialization, crash/recovery serde round-trips, saturating
//! call-allowance arithmetic, and per-function budget overrides.
#![cfg(feature = "sandbox-exec")]

use std::path::PathBuf;

use id_worlds::sandbox::{GuestCall, SandboxLimits};
use id_worlds::world_dev::{DEV_WORLD_ID, DevSources, declared_platform_path};
use id_worlds::world_function_host::{
    Crash, CrashKind, FunctionHost, GUEST_CALLS_PER_CALL, Recovery, RecoveryOutcome, TickBudget,
};
use proptest::prelude::*;

fn safe_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_]{0,15}".prop_map(String::from)
}

fn safe_path_segment() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._/-]{1,32}".prop_map(String::from)
}

fn guest_call_strategy() -> impl Strategy<Value = GuestCall> {
    prop::sample::select(GuestCall::ALL.to_vec())
}

fn crash_kind_strategy() -> impl Strategy<Value = CrashKind> {
    prop_oneof![Just(CrashKind::Trap), Just(CrashKind::FuelExhausted)]
}

proptest! {
    #[test]
    fn dev_sources_snapshot_id_is_deterministic_and_sensitive_to_edits_and_order(
        main_body in "[ -~]{1,64}",
        extra_name in "[a-z]{1,8}\\.roc",
        extra_body in "[ -~]{1,64}",
        mutation in "[a-z0-9]{1,8}",
        seed in any::<u64>(),
    ) {
        prop_assume!(extra_name != "main.roc");
        prop_assert_eq!(DEV_WORLD_ID, "dev-scratch");

        let sources = DevSources {
            dir: PathBuf::from("/tmp/dev-proptest"),
            files: vec![
                ("main.roc".to_owned(), main_body.clone()),
                (extra_name.clone(), extra_body.clone()),
            ],
        };

        let id1 = sources.snapshot_id();
        let id2 = sources.snapshot_id();
        prop_assert_eq!(&id1, &id2);
        prop_assert_eq!(sources.main_source(), main_body.as_str());

        let spec = sources.spec(seed);
        prop_assert_eq!(spec.seed, seed);
        prop_assert!(!spec.native);
        prop_assert_eq!(spec.files, sources.files);

        // Mutating content changes the snapshot identity.
        let mutated = DevSources {
            dir: sources.dir.clone(),
            files: vec![
                ("main.roc".to_owned(), format!("{main_body}{mutation}")),
                (extra_name.clone(), extra_body.clone()),
            ],
        };
        let mutated_id = mutated.snapshot_id();
        prop_assert_ne!(&id1, &mutated_id);

        // Reordering distinct files changes the snapshot identity.
        let reordered = DevSources {
            dir: sources.dir.clone(),
            files: vec![
                (extra_name, extra_body),
                ("main.roc".to_owned(), main_body),
            ],
        };
        let reordered_id = reordered.snapshot_id();
        prop_assert_ne!(&id1, &reordered_id);
    }

    #[test]
    fn declared_platform_path_parses_header_and_ignores_body_after_blank_line(
        platform_path in safe_path_segment(),
        body_path in safe_path_segment(),
        ws in "[ \t]{1,4}",
    ) {
        let header_src = format!("app [main]\n{ws}pf: platform{ws}\"{platform_path}\"\n\nmain = 1\n");
        prop_assert_eq!(declared_platform_path(&header_src), Some(platform_path.clone()));

        // A `platform` declaration only in the body after `\n\n` must be ignored.
        let body_only = format!("app [main]\n\nplatform \"{body_path}\"\n");
        prop_assert_eq!(declared_platform_path(&body_only), None);

        // Identifier boundaries must prevent matching `myplatform` or `platform_v2`.
        let non_boundary = format!(
            "app [main]\nmyplatform \"{platform_path}\"\nplatform_v2 \"{platform_path}\"\n\nmain = 1\n"
        );
        prop_assert_eq!(declared_platform_path(&non_boundary), None);
    }

    #[test]
    fn tick_budget_json_roundtrip_and_unbounded_default(
        world in any::<u64>(),
        per_function in any::<u64>(),
    ) {
        prop_assert_eq!(TickBudget::default(), TickBudget::UNBOUNDED);
        prop_assert_eq!(TickBudget::UNBOUNDED.world, u64::MAX);
        prop_assert_eq!(TickBudget::UNBOUNDED.per_function, u64::MAX);

        let budget = TickBudget { world, per_function };
        let encoded = serde_json::to_string(&budget)
            .map_err(|err| TestCaseError::fail(format!("serialize TickBudget: {err}")))?;
        let decoded: TickBudget = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize TickBudget: {err}")))?;
        prop_assert_eq!(decoded, budget);
    }

    #[test]
    fn crash_and_recovery_json_roundtrips(
        version in any::<u64>(),
        call in guest_call_strategy(),
        kind in crash_kind_strategy(),
        message in "[ -~]{0,48}",
        fuel in any::<u64>(),
        restored in any::<bool>(),
    ) {
        let crash = Crash {
            version,
            call,
            kind,
            message: message.clone(),
            fuel,
        };
        let crash_json = serde_json::to_string(&crash)
            .map_err(|err| TestCaseError::fail(format!("serialize Crash: {err}")))?;
        let crash_back: Crash = serde_json::from_str(&crash_json)
            .map_err(|err| TestCaseError::fail(format!("deserialize Crash: {err}")))?;
        prop_assert_eq!(crash_back, crash);

        let recovered = Recovery {
            version,
            outcome: RecoveryOutcome::Recovered { restored },
        };
        let rec_json = serde_json::to_string(&recovered)
            .map_err(|err| TestCaseError::fail(format!("serialize Recovery: {err}")))?;
        let rec_back: Recovery = serde_json::from_str(&rec_json)
            .map_err(|err| TestCaseError::fail(format!("deserialize Recovery: {err}")))?;
        prop_assert_eq!(rec_back, recovered);

        let failed = Recovery {
            version,
            outcome: RecoveryOutcome::Failed { message },
        };
        let fail_json = serde_json::to_string(&failed)
            .map_err(|err| TestCaseError::fail(format!("serialize failed Recovery: {err}")))?;
        let fail_back: Recovery = serde_json::from_str(&fail_json)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed Recovery: {err}")))?;
        prop_assert_eq!(fail_back, failed);
    }

    #[test]
    fn function_host_call_allowance_saturates_without_overflow(
        fuel in any::<u64>(),
        user in safe_ident(),
        name in safe_ident(),
    ) {
        let limits = SandboxLimits {
            fuel,
            ..SandboxLimits::default()
        };
        let host = FunctionHost::new(limits);
        prop_assert_eq!(host.limits().fuel, fuel);
        prop_assert_eq!(host.call_allowance(), fuel.saturating_mul(GUEST_CALLS_PER_CALL));
        prop_assert_eq!(host.world_tick_fuel(), 0);
        prop_assert_eq!(host.tick_fuel(&user, &name), 0);
        prop_assert_eq!(host.boundary_fuel(&user, &name), 0);
        prop_assert!(host.crashes(&user, &name).is_empty());
        prop_assert!(host.recoveries(&user, &name).is_empty());
    }

    #[test]
    fn function_host_per_function_budget_overrides_and_fallback(
        world_budget in any::<u64>(),
        default_per_fn in any::<u64>(),
        override_budget in any::<u64>(),
        user in safe_ident(),
        fn_a in safe_ident(),
        fn_b in safe_ident(),
    ) {
        prop_assume!(fn_a != fn_b);
        let mut host = FunctionHost::new(SandboxLimits::default());
        let budget = TickBudget {
            world: world_budget,
            per_function: default_per_fn,
        };
        host.set_tick_budget(budget);
        prop_assert_eq!(host.tick_budget(), budget);
        prop_assert_eq!(host.function_budget(&user, &fn_a), default_per_fn);
        prop_assert_eq!(host.function_budget(&user, &fn_b), default_per_fn);

        host.set_function_budget(&user, &fn_a, Some(override_budget));
        prop_assert_eq!(host.function_budget(&user, &fn_a), override_budget);
        prop_assert_eq!(host.function_budget(&user, &fn_b), default_per_fn);

        host.set_function_budget(&user, &fn_a, None);
        prop_assert_eq!(host.function_budget(&user, &fn_a), default_per_fn);
    }
}
