#![cfg(feature = "sandbox-exec")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::world_limits::SandboxLimits;
use id_worlds::world_function_host::FunctionHost;
use id_worlds::world_function_tick::{BindingRecord, DEFAULT_STRIKE_LIMIT, FunctionTickDriver};

#[test]
fn function_tick_driver_binding_lifecycle_and_checkpoint_round_trip() {
    assert_eq!(DEFAULT_STRIKE_LIMIT, 3);

    let host = FunctionHost::new(SandboxLimits::default());
    let mut driver = FunctionTickDriver::new(host);
    driver.set_strike_limit(5);

    assert!(!driver.resume("alice", "bot"));
    driver.bind("alice", "bot");
    assert_eq!(
        driver.record("alice", "bot"),
        Some(BindingRecord {
            strikes: 0,
            suspended: false,
        })
    );
    // Resume reports membership even when there was no suspension to lift.
    assert!(driver.resume("alice", "bot"));
    assert_eq!(
        driver.record("alice", "bot"),
        Some(BindingRecord::default())
    );

    let log = driver.step(1, |_user, _name| Vec::new());
    assert_eq!(log.tick, 1);
    assert_eq!(log.bindings.len(), 1);

    let checkpoint = driver.checkpoint();
    let restored =
        FunctionTickDriver::from_checkpoint(SandboxLimits::default(), checkpoint, |_h| None)
            .unwrap();
    assert_eq!(
        restored.record("alice", "bot"),
        driver.record("alice", "bot")
    );
    assert!(restored.record("alice", "bot").is_some());

    assert!(driver.unbind("alice", "bot"));
    assert!(!driver.unbind("alice", "bot"));
    assert!(!driver.resume("alice", "bot"));
}
