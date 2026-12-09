#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use id_core::connectivity::{DIAL_TIMEOUT, HOME_RELAY_DEADLINE, within};

#[test]
fn connectivity_deadline_constants_match_policy() {
    assert_eq!(DIAL_TIMEOUT, Duration::from_secs(45));
    assert_eq!(HOME_RELAY_DEADLINE, Duration::from_secs(10));
}

#[tokio::test]
async fn within_returns_ok_for_immediate_and_fast_futures() {
    let immediate = within(Duration::from_secs(1), "immediate check", async {
        anyhow::Ok("ready")
    })
    .await
    .unwrap();
    assert_eq!(immediate, "ready");

    let delayed = within(Duration::from_secs(1), "short sleep", async {
        tokio::time::sleep(Duration::from_millis(5)).await;
        anyhow::Ok(42usize)
    })
    .await
    .unwrap();
    assert_eq!(delayed, 42);
}
