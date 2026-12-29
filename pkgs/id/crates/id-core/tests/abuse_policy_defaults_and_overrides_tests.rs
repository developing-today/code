//! ABI drift audit (2026-12-28T21:06:40Z, base 97bb2e6f403f): pure Rust
//! integration test suite exercising pkgs/id/crates/id-core/src/abuse.rs
//! with zero FFI symbols, host shims, or Roc platform bindings; no drift against
//! pkgs/id/examples/roc-world/ABI.md, pkgs/id/examples/roc-web-wasm/ABI.md, or
//! pkgs/id/examples/roc-stdio/platform.roc. (Refs #20792, Refs #20785)
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::abuse::{AbusePolicy, BudgetLimit, BudgetPolicy};

#[test]
fn default_policies_and_counterparty_override_lookup() {
    let policy = AbusePolicy::default();
    assert_eq!(policy.authorized.frames_per_sec, 60);
    assert_eq!(policy.authorized.frame_burst, 180);
    assert_eq!(policy.pre_authorization.frames_per_sec, 10);
    assert_eq!(policy.pre_authorization.frame_burst, 30);
    assert_eq!(policy.max_connections_per_peer, 4);

    let peer_special = [9u8; 32];
    let peer_default = [1u8; 32];
    let custom = vec![BudgetLimit::bytes(5_000, 1024)];
    let mut budgets = BudgetPolicy::default();
    budgets
        .counterparty_overrides
        .push((peer_special, custom.clone()));

    assert_eq!(budgets.limits_for_peer(&peer_special), custom.as_slice());
    assert_eq!(
        budgets.limits_for_peer(&peer_default),
        budgets.per_peer.as_slice()
    );
}
