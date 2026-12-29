//! Injected clock for the world actor and scheduler.
//!
//! Every *time decision* the actor and scheduler make — when a schedule or
//! tick is due, whether a capability has expired, how long ago a chat line
//! was sent — reads through [`Clock`]. The default is the process's real
//! [`SystemClock`]; tests swap in a [`ManualClock`] they advance by hand, so
//! schedule and tick tests run without sleeping.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// A source of wall-clock and monotonic time for the world runtime.
///
/// `Debug` is required so a [`crate::world::WorldCore`] holding an
/// `Arc<dyn Clock>` can keep its derived `Debug`.
pub trait Clock: std::fmt::Debug + Send + Sync + 'static {
    /// Milliseconds since the Unix epoch. This is the scheduler's absolute
    /// time: schedule due times and capability expiries are compared against
    /// it.
    fn now_ms(&self) -> u64;

    /// A monotonic instant, used for tick deadlines and loop wakeups.
    fn now_instant(&self) -> Instant;
}

/// The process's real clock.
#[derive(Debug)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        crate::time::unix_ms()
    }

    fn now_instant(&self) -> Instant {
        Instant::now()
    }
}

/// A clock a test advances by hand. [`ManualClock::advance`] moves `now_ms`
/// and `now_instant` forward together, so a schedule due at `now_ms() + N`
/// also crosses the monotonic deadline `now_instant() + N`.
///
/// The two faces share a single `AtomicU64` offset over a construction-time
/// base, so an `Arc<ManualClock>` can be advanced from the test while the
/// actor reads it through `Arc<dyn Clock>`.
#[derive(Debug)]
pub struct ManualClock {
    /// Milliseconds since the Unix epoch at construction.
    epoch_ms: u64,
    /// The monotonic instant that `epoch_ms` corresponds to.
    base: Instant,
    /// Milliseconds advanced past `epoch_ms`, for both faces.
    offset_ms: AtomicU64,
}

impl ManualClock {
    /// A clock that starts at `epoch_ms` (unix milliseconds) and the current
    /// monotonic instant.
    #[must_use]
    pub fn new(epoch_ms: u64) -> Self {
        Self {
            epoch_ms,
            base: Instant::now(),
            offset_ms: AtomicU64::new(0),
        }
    }

    /// Advance both faces of the clock by `ms` milliseconds, saturating at
    /// `u64::MAX` so the offset never wraps backward.
    pub fn advance(&self, ms: u64) {
        let _ = self
            .offset_ms
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |current| {
                Some(current.saturating_add(ms))
            });
    }
}

impl Clock for ManualClock {
    fn now_ms(&self) -> u64 {
        self.epoch_ms
            .saturating_add(self.offset_ms.load(Ordering::SeqCst))
    }

    fn now_instant(&self) -> Instant {
        self.base + Duration::from_millis(self.offset_ms.load(Ordering::SeqCst))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        #[test]
        fn prop_manual_clock_advances_wall_and_monotonic_in_lockstep(
            epoch_ms in any::<u64>(),
            steps in proptest::collection::vec(0_u64..=10_000_000_u64, 0..32),
        ) {
            let clock = ManualClock::new(epoch_ms);
            let start_instant = clock.now_instant();
            let mut total_ms: u64 = 0;
            let mut prev_ms = clock.now_ms();
            let mut prev_instant = start_instant;

            for step in steps {
                clock.advance(step);
                total_ms = total_ms.saturating_add(step);
                let now_ms = clock.now_ms();
                let now_instant = clock.now_instant();

                prop_assert_eq!(now_ms, epoch_ms.saturating_add(total_ms));
                prop_assert!(now_ms >= prev_ms);
                prop_assert!(now_instant >= prev_instant);
                prop_assert_eq!(
                    now_instant.duration_since(start_instant),
                    Duration::from_millis(total_ms)
                );

                prev_ms = now_ms;
                prev_instant = now_instant;
            }
        }

        #[test]
        fn prop_manual_clock_advance_saturates_without_wrapping(
            epoch_ms in any::<u64>(),
            first in (u64::MAX - 10_000)..=u64::MAX,
            extra in 1_u64..=100_000_u64,
        ) {
            let clock = ManualClock::new(epoch_ms);
            clock.advance(first);
            let after_first = clock.now_ms();
            clock.advance(extra);
            let after_second = clock.now_ms();

            prop_assert!(after_second >= after_first);
            prop_assert_eq!(after_second, u64::MAX);
        }
    }
}
