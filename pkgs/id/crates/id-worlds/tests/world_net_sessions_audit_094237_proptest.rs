//! Property-based and boundary integration tests for
//! `id_worlds::world_net::{WorldSessionHandle, WorldSessions}` (`#3845`, `#16255`).
//!
//! Run `094237` (`Refs #20785`). Produced statically without a local Rust
//! toolchain (`compiled_by_producer: false`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_worlds::world_net::WorldSessions;
use iroh::{
    Endpoint,
    endpoint::{RelayMode, presets},
};
use proptest::prelude::*;

async fn local_endpoint() -> Endpoint {
    Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await
        .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(8))]

    /// A freshly constructed `WorldSessions` coordinator reports zero endpoints,
    /// zero live sessions, and clean `Debug` formatting, and `close_all()` is
    /// idempotent across repeated invocations.
    #[test]
    fn prop_empty_world_sessions_counts_and_idempotent_close_all(
        close_calls in 1usize..=5usize,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let ep = local_endpoint().await;
            let mut sessions = WorldSessions::new(ep);
            prop_assert_eq!(sessions.endpoint_count(), 0);
            prop_assert_eq!(sessions.session_count(), 0);

            let dbg = format!("{sessions:?}");
            prop_assert!(dbg.contains("WorldSessions"), "unexpected Debug output: {dbg}");

            for _ in 0..close_calls {
                sessions.close_all();
                prop_assert_eq!(sessions.endpoint_count(), 0);
                prop_assert_eq!(sessions.session_count(), 0);
            }
            Ok(())
        })?;
    }
}

#[tokio::test]
async fn boundary_world_sessions_empty_lifecycle_and_debug() {
    let ep = local_endpoint().await;
    let mut sessions = WorldSessions::new(ep);
    assert_eq!(sessions.endpoint_count(), 0);
    assert_eq!(sessions.session_count(), 0);
    assert!(format!("{sessions:?}").contains("WorldSessions"));

    // Repeated `close_all` on an empty coordinator is a safe no-op.
    sessions.close_all();
    sessions.close_all();
    assert_eq!(sessions.endpoint_count(), 0);
    assert_eq!(sessions.session_count(), 0);
}
