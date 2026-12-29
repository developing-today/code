#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use id_web::{
    DEFAULT_REGISTER_LIMIT, DEFAULT_REGISTER_WINDOW, DEFAULT_SAVE_COOLDOWN, RegisterRateLimiter,
    SaveRateLimiter,
};

#[test]
fn default_rate_limiter_constants_match_contract() {
    assert_eq!(DEFAULT_SAVE_COOLDOWN, Duration::from_secs(5));
    assert_eq!(DEFAULT_REGISTER_LIMIT, 10);
    assert_eq!(DEFAULT_REGISTER_WINDOW, Duration::from_secs(60));
}

#[tokio::test]
async fn save_rate_limiter_permit_drop_vs_complete_semantics() {
    let limiter = SaveRateLimiter::new(Duration::from_secs(5));

    {
        let _permit = limiter.acquire("doc.md").await.unwrap();
        assert!(limiter.acquire("doc.md").await.is_err());
        assert!(limiter.acquire("other.md").await.is_ok());
    }

    // Dropped permit without complete leaves no cooldown.
    let permit = limiter.acquire("doc.md").await.unwrap();
    permit.complete().await;
    assert!(limiter.check("doc.md").await.is_err());
    assert!(limiter.check("other.md").await.is_ok());
}

#[tokio::test]
async fn register_rate_limiter_isolates_sources_and_handles_zero_limit() {
    let limiter = RegisterRateLimiter::new(2, Duration::from_secs(60));
    limiter.check("10.0.0.1").await.unwrap();
    limiter.record("10.0.0.1").await;
    limiter.record("10.0.0.1").await;
    assert!(limiter.check("10.0.0.1").await.is_err());
    limiter.check("10.0.0.2").await.unwrap();

    let closed = RegisterRateLimiter::new(0, Duration::from_secs(10));
    assert_eq!(
        closed.check("10.0.0.2").await.unwrap_err(),
        Duration::from_secs(10)
    );
}
