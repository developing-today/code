#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use id_core::connectivity::within;

#[tokio::test]
async fn within_timeout_error_includes_duration_and_step_description() {
    let limit = Duration::from_millis(15);
    let err = within::<()>(limit, "resolving relay map", std::future::pending())
        .await
        .unwrap_err();

    let msg = err.to_string();
    assert!(msg.contains("timed out after"), "{msg}");
    assert!(msg.contains("15ms"), "{msg}");
    assert!(msg.contains("while resolving relay map"), "{msg}");
}
