//! Fixed-window rate limiting (#16655): the claim/approval
//! surface and session establishment are the provider's first
//! authenticated write surface, and #13972 §4 names claim spam as
//! the residual risk of the pending-claim model. Every attempt on
//! those surfaces passes a limiter first; an over-limit attempt is
//! denied (and audited by the caller) before any store work.
//!
//! The limiter is deliberately small: per-(bucket, key) counters
//! over a fixed window, in memory like the code and session
//! stores. Buckets separate the surfaces (`session`, `account`)
//! so one surface's pressure never consumes another's budget.

use crate::registry::now_unix;
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Default)]
pub struct RateLimiter {
    windows: Mutex<HashMap<(String, String), (i64, u32)>>,
}

impl RateLimiter {
    pub fn new() -> Self {
        RateLimiter {
            windows: Mutex::new(HashMap::new()),
        }
    }

    /// Record one attempt for `(bucket, key)` and report whether
    /// it is within `limit` attempts per `window_secs`. A poisoned
    /// lock fails closed (the attempt is refused).
    pub fn allow(&self, bucket: &str, key: &str, limit: u32, window_secs: i64) -> bool {
        self.allow_at(bucket, key, limit, window_secs, now_unix())
    }

    fn allow_at(&self, bucket: &str, key: &str, limit: u32, window_secs: i64, now: i64) -> bool {
        let mut map = match self.windows.lock() {
            Ok(m) => m,
            Err(_) => return false,
        };
        // Prune windows that have fully expired so the map stays
        // bounded by the set of recently-active keys.
        map.retain(|_, (start, _)| now - *start < window_secs.max(1));
        let entry = map
            .entry((bucket.to_string(), key.to_string()))
            .or_insert((now, 0));
        if now - entry.0 >= window_secs {
            *entry = (now, 0);
        }
        entry.1 += 1;
        entry.1 <= limit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limit_trips_and_window_resets() {
        // Oracle: #16655 acceptance — attempts up to the limit are
        // allowed, the next is refused, and a fresh window re-allows.
        let limiter = RateLimiter::new();
        let t0 = 1_000_000;
        assert!(limiter.allow_at("account", "drew", 3, 60, t0));
        assert!(limiter.allow_at("account", "drew", 3, 60, t0 + 1));
        assert!(limiter.allow_at("account", "drew", 3, 60, t0 + 2));
        assert!(!limiter.allow_at("account", "drew", 3, 60, t0 + 3));
        assert!(limiter.allow_at("account", "drew", 3, 60, t0 + 61));
    }

    #[test]
    fn buckets_and_keys_are_independent() {
        let limiter = RateLimiter::new();
        let t0 = 1_000_000;
        assert!(limiter.allow_at("account", "drew", 1, 60, t0));
        assert!(!limiter.allow_at("account", "drew", 1, 60, t0));
        // A different key, and the same key in another bucket, keep
        // their own budgets.
        assert!(limiter.allow_at("account", "other", 1, 60, t0));
        assert!(limiter.allow_at("session", "drew", 1, 60, t0));
    }
}
