#![allow(clippy::unwrap_used, clippy::expect_used)]

use idp_provider::ratelimit::RateLimiter;

#[test]
fn rate_limiter_enforces_quota_per_bucket_and_key() {
    let limiter = RateLimiter::new();

    assert!(limiter.allow("session", "acct-1", 2, 60));
    assert!(limiter.allow("session", "acct-1", 2, 60));
    assert!(!limiter.allow("session", "acct-1", 2, 60));

    // Different key in the same bucket has its own quota.
    assert!(limiter.allow("session", "acct-2", 2, 60));

    // Same key in a different bucket has its own quota.
    assert!(limiter.allow("passkey", "acct-1", 1, 60));
    assert!(!limiter.allow("passkey", "acct-1", 1, 60));
}
