#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use anyhow::Context as _;
use id_core::connectivity::within;

#[tokio::test]
async fn within_preserves_inner_error_and_context_without_timeout_wrapping() {
    let err = within::<()>(Duration::from_secs(5), "dialing peer", async {
        let base: anyhow::Result<()> = Err(anyhow::anyhow!("connection refused"));
        base.context("transport handshake")
    })
    .await
    .unwrap_err();

    let full = format!("{err:#}");
    assert!(full.contains("transport handshake"), "{full}");
    assert!(full.contains("connection refused"), "{full}");
    assert!(!full.contains("timed out"), "{full}");
}
