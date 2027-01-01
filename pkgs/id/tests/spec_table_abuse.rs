#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived test tables for `id_core::abuse`.
//!
//! Covers `Refusal` retry clamping and permanent-block semantics, `AbusePolicy`
//! defaults, `AbuseEvaluator` per-endpoint connection caps, token-bucket refill
//! and oversize refusal rules, atomic frame+byte admission, and idle pruning.
//!
//! # ABI.md Drift Audit (`2027-01-01T06:21:12Z`)
//!
//! Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` at base `8e0e8d1928f575c4fc1c6cf846b5eb3d935ca9da`.
//!
//! - **Surface**: Pure Rust `id` spec-table test suite for `id_core::abuse` (`Refusal`,
//!   `AbusePolicy`, `AbuseEvaluator`); defines no `extern "C"`, `#[no_mangle]`, `roc_fx_*`, or
//!   `roc_alloc` FFI symbols.
//! - **Drift Status**: Zero ABI drift detected; no Roc host/guest calling-convention boundary is
//!   crossed by this test module.

use id_core::abuse::{
    ABUSE_COUNTER_RETENTION_MS, AbuseEvaluator, AbusePolicy, BucketLimits, RETRY_CAP_MS,
    RETRY_FLOOR_MS, Refusal, RefusalError, RefusalReason,
};

fn small_policy() -> AbusePolicy {
    AbusePolicy {
        authorized: BucketLimits {
            frames_per_sec: 2,
            frame_burst: 3,
            bytes_per_sec: 100,
            byte_burst: 250,
        },
        pre_authorization: BucketLimits {
            frames_per_sec: 1,
            frame_burst: 2,
            bytes_per_sec: 50,
            byte_burst: 100,
        },
        max_connections_per_peer: 2,
    }
}

#[test]
fn refusal_retry_clamping_and_permanent_block_table() {
    assert_eq!(RETRY_FLOOR_MS, 1_000);
    assert_eq!(RETRY_CAP_MS, 60_000);
    assert_eq!(ABUSE_COUNTER_RETENTION_MS, 86_400_000);

    let cases = [
        (
            "below floor clamps up to 1000ms",
            Refusal::new(RefusalReason::RateLimited, 0),
            Some(1_000),
            Some(1),
        ),
        (
            "interior value preserved and ceil rounded",
            Refusal::new(RefusalReason::BudgetExhausted, 1_001),
            Some(1_001),
            Some(2),
        ),
        (
            "above cap clamps down to 60000ms",
            Refusal::new(RefusalReason::Unauthorized, 120_000),
            Some(60_000),
            Some(60),
        ),
        (
            "operator block ignores delay and has no retry",
            Refusal::new(RefusalReason::BlockedByOperator, 5_000),
            None,
            None,
        ),
        (
            "request too large ignores delay and has no retry",
            Refusal::new(RefusalReason::RequestTooLarge, 5_000),
            None,
            None,
        ),
        (
            "blocked_by_operator helper",
            Refusal::blocked_by_operator(),
            None,
            None,
        ),
        (
            "request_too_large helper",
            Refusal::request_too_large(),
            None,
            None,
        ),
    ];

    for (label, refusal, expected_ms, expected_secs) in cases {
        assert_eq!(refusal.retry_after_ms, expected_ms, "{label}");
        assert_eq!(refusal.retry_after_secs_ceil(), expected_secs, "{label}");
        let err = RefusalError::from(refusal);
        assert_eq!(err.0, refusal, "{label}");
        assert!(!err.to_string().is_empty(), "{label}");
    }
}

#[test]
fn default_policy_matches_documented_limits() {
    let policy = AbusePolicy::default();
    assert_eq!(policy.authorized.frames_per_sec, 60);
    assert_eq!(policy.authorized.frame_burst, 180);
    assert_eq!(policy.authorized.bytes_per_sec, 512 * 1024);
    assert_eq!(policy.authorized.byte_burst, 4 * 1024 * 1024);
    assert_eq!(policy.pre_authorization.frames_per_sec, 10);
    assert_eq!(policy.pre_authorization.frame_burst, 30);
    assert_eq!(policy.max_connections_per_peer, 4);
}

#[test]
fn evaluator_connection_cap_and_close_semantics() {
    let local = [0x01; 32];
    let peer_a = [0xaa; 32];
    let peer_b = [0xbb; 32];
    let mut eval = AbuseEvaluator::new(small_policy(), local);

    let c1 = eval.open_connection(peer_a, 1_000).unwrap();
    let c2 = eval.open_connection(peer_a, 1_000).unwrap();
    assert_ne!(c1, c2);
    assert_eq!(eval.active_connection_count(&peer_a), 2);

    // Third concurrent connection for peer_a is refused; peer_b still succeeds.
    let refused = eval.open_connection(peer_a, 1_000).unwrap_err();
    assert_eq!(refused.reason, RefusalReason::RateLimited);
    assert!(refused.retry_after_ms.is_some());

    let cb = eval.open_connection(peer_b, 1_000).unwrap();
    assert_eq!(eval.active_connection_count(&peer_b), 1);

    // Closing one frees a slot for peer_a.
    eval.close_connection(&peer_a, c1);
    assert_eq!(eval.active_connection_count(&peer_a), 1);
    let c3 = eval.open_connection(peer_a, 1_000).unwrap();
    assert_ne!(c3, c1);
    assert_ne!(c3, c2);
    eval.close_connection(&peer_a, c2);
    eval.close_connection(&peer_a, c3);
    eval.close_connection(&peer_b, cb);
    assert_eq!(eval.active_connection_count(&peer_a), 0);
}

#[test]
fn evaluator_frame_byte_oversize_and_refill_matrix() {
    let local = [0x02; 32];
    let peer = [0xcc; 32];
    let mut eval = AbuseEvaluator::new(small_policy(), local);

    // Oversize byte cost exceeds burst (250) -> permanent RequestTooLarge.
    let oversize = eval.check_bytes(peer, true, 251, 1_000).unwrap_err();
    assert_eq!(oversize, Refusal::request_too_large());

    // Pre-auth frame burst is 2: two pass, third fails with RateLimited.
    assert!(eval.check_frame(peer, false, 1_000).is_ok());
    assert!(eval.check_frame(peer, false, 1_000).is_ok());
    let third = eval.check_frame(peer, false, 1_000).unwrap_err();
    assert_eq!(third.reason, RefusalReason::RateLimited);
    assert_eq!(third.retry_after_ms, Some(1_000));

    // After 1000 ms, 1 pre-auth frame refills and is admitted.
    assert!(eval.check_frame(peer, false, 2_000).is_ok());

    // Atomic frame+bytes: if bytes exceed burst, frame bucket is not charged.
    let atomic_oversize = eval
        .check_frame_and_bytes(peer, true, 251, 2_000)
        .unwrap_err();
    assert_eq!(atomic_oversize, Refusal::request_too_large());
    // All 3 authorized burst frames remain available.
    assert!(eval.check_frame_and_bytes(peer, true, 50, 2_000).is_ok());
    assert!(eval.check_frame_and_bytes(peer, true, 50, 2_000).is_ok());
    assert!(eval.check_frame_and_bytes(peer, true, 50, 2_000).is_ok());
    let fourth = eval
        .check_frame_and_bytes(peer, true, 50, 2_000)
        .unwrap_err();
    assert_eq!(fourth.reason, RefusalReason::RateLimited);

    // Once buckets fully refill with 0 open connections, pruning evicts the peer.
    assert_eq!(eval.prune_idle_endpoints(2_000), 0);
    assert_eq!(eval.prune_idle_endpoints(100_000), 1);
}
