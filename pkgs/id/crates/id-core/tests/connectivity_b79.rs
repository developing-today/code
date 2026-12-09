#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use id_core::connectivity::{DIAL_TIMEOUT, HOME_RELAY_DEADLINE, RelayPolicy, public_builder, within};

#[test]
fn relay_policy_from_no_relay_and_constants() {
    assert_eq!(RelayPolicy::default(), RelayPolicy::N0);
    assert_eq!(RelayPolicy::from_no_relay(false), RelayPolicy::N0);
    assert_eq!(RelayPolicy::from_no_relay(true), RelayPolicy::Disabled);
    assert_eq!(DIAL_TIMEOUT, Duration::from_secs(45));
    assert_eq!(HOME_RELAY_DEADLINE, Duration::from_secs(10));
    let _builder = public_builder(RelayPolicy::Disabled);
}

#[tokio::test]
async fn within_returns_ok_before_deadline_and_errors_on_timeout() {
    let ok = within(Duration::from_secs(1), "fast-op", async { 42u32 })
        .await
        .unwrap();
    assert_eq!(ok, 42);

    let err = within(Duration::from_millis(10), "slow-op", async {
        tokio::time::sleep(Duration::from_secs(5)).await;
    })
    .await
    .unwrap_err();
    assert!(err.to_string().contains("slow-op"));
}
