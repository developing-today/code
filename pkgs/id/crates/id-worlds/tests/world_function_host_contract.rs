#![cfg(feature = "sandbox-exec")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::world_limits::SandboxLimits;
use id_worlds::world_function_host::{
    FunctionHost, FunctionInvocation, FunctionTickError, GUEST_CALLS_PER_CALL, TickBudget,
};

#[test]
fn function_host_budgets_duplicate_detection_and_checkpoint_round_trip() {
    assert_eq!(GUEST_CALLS_PER_CALL, 3);

    let mut host = FunctionHost::new(SandboxLimits::default());
    let budget = TickBudget {
        world: 100_000,
        per_function: 25_000,
    };
    host.set_tick_budget(budget);
    assert_eq!(host.tick_budget(), budget);
    assert_eq!(host.function_budget("alice", "fn_a"), 25_000);

    host.set_function_budget("alice", "fn_a", Some(10_000));
    assert_eq!(host.function_budget("alice", "fn_a"), 10_000);
    assert!(!host.awaiting_recovery("alice", "fn_a"));
    assert!(host.crashes("alice", "fn_a").is_empty());
    assert!(host.recoveries("alice", "fn_a").is_empty());

    let dup = host.run_tick(
        1,
        vec![
            FunctionInvocation {
                user: "alice".to_owned(),
                name: "fn_a".to_owned(),
                input: Vec::new(),
            },
            FunctionInvocation {
                user: "alice".to_owned(),
                name: "fn_a".to_owned(),
                input: Vec::new(),
            },
        ],
    );
    assert_eq!(
        dup,
        Err(FunctionTickError::DuplicateBinding {
            user: "alice".to_owned(),
            name: "fn_a".to_owned(),
        })
    );

    let cp = host.checkpoint();
    let restored =
        FunctionHost::from_checkpoint(SandboxLimits::default(), cp, |_hash| None).unwrap();
    assert_eq!(restored.tick_budget(), budget);
}
