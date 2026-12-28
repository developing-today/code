//! Compile credits: the metering-based charge for compiles that miss the cache (IDEA-0413,
//! design `doc/2026-11-05_design_id5965.md` §5, refs #23061).
//!
//! The compiled-world cache logs a miss's compiler cost and charges nothing. This ledger is the
//! charge the design specifies, kept apart from runtime fuel:
//!
//! - **Price.** One credit is one compiler CPU-second. A cache hit costs 0, because avoiding a
//!   compile is what the economics reward. A successful compile costs its measured time, rounded
//!   up to whole credits. A failed compile costs a quarter of that, at least one credit, so honest
//!   iteration stays cheap and a compiler denial of service does not run free.
//! - **Delay, not denial.** Each author has a token bucket that holds up to `burst` credits and
//!   refills at `refill_per_day`. [`CreditLedger::admit`] lets a compile start once the bucket
//!   covers its estimate, and otherwise names the second it will. A compile is never refused for
//!   credits, and the author's running worlds are never touched: the delay lands on the next
//!   version's arrival.
//! - **Charge what it cost.** [`CreditLedger::charge`] debits the measured price after the job.
//!   If the job cost more than the bucket held, the balance goes negative, and the debt delays
//!   the author's next compile until refill covers it.
//! - **The house is metered, not charged.** An admin's compiles are priced and recorded, and
//!   never debited or delayed.
//!
//! Balances are kept in milli-credits so a refill between whole credits is not lost. The
//! ledger holds no clock: the caller passes Unix seconds.

use std::collections::{BTreeMap, BTreeSet};

/// Seconds in a day, the refill period.
pub const DAY_SECS: u64 = 24 * 60 * 60;

/// How one compile job ended, with its measured compiler time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompileResult {
    /// The cache served it: no compile ran.
    CacheHit,
    /// The compile succeeded after `cpu_ms` of compiler time.
    Succeeded {
        /// Measured compiler CPU milliseconds (wall clock when CPU time is unavailable).
        cpu_ms: u64,
    },
    /// The compile failed (source error or validation refusal) after `cpu_ms`.
    Failed {
        /// Measured compiler CPU milliseconds.
        cpu_ms: u64,
    },
}

impl CompileResult {
    /// The price in whole credits (§5.1).
    #[must_use]
    pub const fn credits(self) -> u64 {
        match self {
            Self::CacheHit => 0,
            Self::Succeeded { cpu_ms } => cpu_ms.div_ceil(1000),
            Self::Failed { cpu_ms } => {
                let quarter = cpu_ms.div_ceil(4000);
                if quarter == 0 { 1 } else { quarter }
            }
        }
    }
}

/// One author's bucket limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BucketLimits {
    /// The most credits the bucket holds.
    pub burst: u64,
    /// Credits refilled per day.
    pub refill_per_day: u64,
}

/// Whether a compile may start now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admission {
    /// Start now.
    Now,
    /// Start at this Unix second, when the bucket will cover the estimate.
    At(u64),
    /// The estimate is above the bucket's size, so waiting would never cover it. The job starts
    /// when the bucket is full, the most it can ever hold, at this Unix second.
    WhenFull(u64),
}

/// The record of one charge, for the metering stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreditCharge {
    /// The author.
    pub author: String,
    /// The price in credits.
    pub credits: u64,
    /// Whether it was debited (`false` for an admin).
    pub debited: bool,
    /// The balance after, in milli-credits (may be negative after an overrun).
    pub balance_milli: i128,
}

#[derive(Debug, Clone)]
struct Bucket {
    limits: BucketLimits,
    milli: i128,
    at: u64,
}

impl Bucket {
    fn refilled(&self, now: u64) -> i128 {
        let elapsed = i128::from(now.saturating_sub(self.at));
        let refill = elapsed * i128::from(self.limits.refill_per_day) * 1000 / i128::from(DAY_SECS);
        (self.milli + refill).min(i128::from(self.limits.burst) * 1000)
    }

    fn advance(&mut self, now: u64) {
        if now > self.at {
            self.milli = self.refilled(now);
            self.at = now;
        }
    }

    /// The first second at which the bucket holds `need` milli-credits, from `now`.
    fn second_covering(&self, need: i128, now: u64) -> Option<u64> {
        let have = self.refilled(now);
        if have >= need {
            return Some(now);
        }
        if self.limits.refill_per_day == 0 {
            return None;
        }
        let missing = need - have;
        let per_day = i128::from(self.limits.refill_per_day) * 1000;
        let secs = (missing * i128::from(DAY_SECS) + per_day - 1) / per_day;
        u64::try_from(secs)
            .ok()
            .map(|secs| now.saturating_add(secs))
    }
}

/// Per-author compile credit buckets.
#[derive(Debug, Clone, Default)]
pub struct CreditLedger {
    buckets: BTreeMap<String, Bucket>,
    admins: BTreeSet<String>,
}

impl CreditLedger {
    /// An empty ledger.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets `author`'s limits. A new bucket starts full at `now`; an existing one keeps its
    /// balance, capped at the new size.
    pub fn set_limits(&mut self, author: impl Into<String>, limits: BucketLimits, now: u64) {
        let author = author.into();
        let bucket = self.buckets.entry(author).or_insert_with(|| Bucket {
            limits,
            milli: i128::from(limits.burst) * 1000,
            at: now,
        });
        bucket.advance(now);
        bucket.limits = limits;
        bucket.milli = bucket.milli.min(i128::from(limits.burst) * 1000);
    }

    /// Marks `author` as an admin: metered, never debited or delayed.
    pub fn set_admin(&mut self, author: impl Into<String>) {
        self.admins.insert(author.into());
    }

    /// `author`'s balance at `now`, in milli-credits, or `None` without limits.
    #[must_use]
    pub fn balance_milli(&self, author: &str, now: u64) -> Option<i128> {
        self.buckets.get(author).map(|bucket| bucket.refilled(now))
    }

    /// When a compile estimated at `estimate` credits may start. An author with no limits set
    /// and no admin mark has an empty bucket that never refills, so the answer is to wait for
    /// limits, given as [`Admission::WhenFull`] at `u64::MAX`.
    #[must_use]
    pub fn admit(&self, author: &str, estimate: u64, now: u64) -> Admission {
        if self.admins.contains(author) {
            return Admission::Now;
        }
        let Some(bucket) = self.buckets.get(author) else {
            return Admission::WhenFull(u64::MAX);
        };
        let need = i128::from(estimate) * 1000;
        let cap = i128::from(bucket.limits.burst) * 1000;
        if need > cap {
            let full = bucket.second_covering(cap, now).unwrap_or(u64::MAX);
            return Admission::WhenFull(full);
        }
        match bucket.second_covering(need, now) {
            Some(at) if at == now => Admission::Now,
            Some(at) => Admission::At(at),
            None => Admission::WhenFull(u64::MAX),
        }
    }

    /// Debits the price of `result` from `author` at `now`. An admin, or an author with no
    /// limits, is recorded without a debit.
    pub fn charge(&mut self, author: &str, result: CompileResult, now: u64) -> CreditCharge {
        let credits = result.credits();
        let admin = self.admins.contains(author);
        let bucket = if admin {
            None
        } else {
            self.buckets.get_mut(author)
        };
        let (debited, balance_milli) = match bucket {
            Some(bucket) => {
                bucket.advance(now);
                bucket.milli -= i128::from(credits) * 1000;
                (true, bucket.milli)
            }
            None => (false, 0),
        };
        CreditCharge {
            author: author.to_owned(),
            credits,
            debited,
            balance_milli,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const LIMITS: BucketLimits = BucketLimits {
        burst: 60,
        refill_per_day: 86_400,
    };

    #[test]
    fn hits_are_free_and_failures_cost_a_quarter_with_a_floor() {
        assert_eq!(CompileResult::CacheHit.credits(), 0);
        assert_eq!(CompileResult::Succeeded { cpu_ms: 1 }.credits(), 1);
        assert_eq!(CompileResult::Succeeded { cpu_ms: 2_500 }.credits(), 3);
        assert_eq!(CompileResult::Failed { cpu_ms: 0 }.credits(), 1);
        assert_eq!(CompileResult::Failed { cpu_ms: 8_000 }.credits(), 2);
        assert_eq!(CompileResult::Failed { cpu_ms: 8_001 }.credits(), 3);
    }

    #[test]
    fn a_full_bucket_admits_now_and_a_drained_one_names_the_second() {
        let mut ledger = CreditLedger::new();
        // One credit refills per second.
        ledger.set_limits("ann", LIMITS, 0);
        assert_eq!(ledger.admit("ann", 60, 0), Admission::Now);
        let charge = ledger.charge("ann", CompileResult::Succeeded { cpu_ms: 50_000 }, 0);
        assert_eq!(charge.credits, 50);
        assert_eq!(charge.balance_milli, 10_000);
        assert_eq!(ledger.admit("ann", 10, 0), Admission::Now);
        assert_eq!(ledger.admit("ann", 30, 0), Admission::At(20));
        assert_eq!(ledger.admit("ann", 30, 20), Admission::Now);
        assert_eq!(
            ledger.balance_milli("ann", 1_000),
            Some(60_000),
            "refill stops at burst"
        );
    }

    #[test]
    fn an_overrun_goes_negative_and_delays_the_next_compile() {
        let mut ledger = CreditLedger::new();
        ledger.set_limits("ann", LIMITS, 0);
        ledger.charge("ann", CompileResult::Succeeded { cpu_ms: 100_000 }, 0);
        assert_eq!(ledger.balance_milli("ann", 0), Some(-40_000));
        assert_eq!(ledger.admit("ann", 1, 0), Admission::At(41));
        assert_eq!(ledger.charge("ann", CompileResult::CacheHit, 5).credits, 0);
        assert_eq!(
            ledger.balance_milli("ann", 5),
            Some(-35_000),
            "a hit costs nothing"
        );
    }

    #[test]
    fn an_estimate_above_the_bucket_waits_for_a_full_bucket_not_forever() {
        let mut ledger = CreditLedger::new();
        ledger.set_limits("ann", LIMITS, 0);
        ledger.charge("ann", CompileResult::Succeeded { cpu_ms: 60_000 }, 0);
        assert_eq!(ledger.admit("ann", 500, 0), Admission::WhenFull(60));
        let slow = BucketLimits {
            burst: 10,
            refill_per_day: 0,
        };
        ledger.set_limits("bob", slow, 0);
        ledger.charge("bob", CompileResult::Succeeded { cpu_ms: 10_000 }, 0);
        assert_eq!(ledger.admit("bob", 1, 0), Admission::WhenFull(u64::MAX));
        assert_eq!(ledger.admit("nobody", 1, 0), Admission::WhenFull(u64::MAX));
    }

    #[test]
    fn admins_are_metered_but_never_debited_or_delayed() {
        let mut ledger = CreditLedger::new();
        ledger.set_admin("root");
        assert_eq!(ledger.admit("root", 1_000_000, 0), Admission::Now);
        let charge = ledger.charge("root", CompileResult::Succeeded { cpu_ms: 9_000 }, 0);
        assert_eq!(
            charge,
            CreditCharge {
                author: "root".to_owned(),
                credits: 9,
                debited: false,
                balance_milli: 0,
            }
        );
    }

    #[test]
    fn lowering_limits_caps_the_balance_and_keeps_debt() {
        let mut ledger = CreditLedger::new();
        ledger.set_limits("ann", LIMITS, 0);
        let small = BucketLimits {
            burst: 5,
            refill_per_day: 86_400,
        };
        ledger.set_limits("ann", small, 10);
        assert_eq!(ledger.balance_milli("ann", 10), Some(5_000));
        ledger.charge("ann", CompileResult::Succeeded { cpu_ms: 20_000 }, 10);
        ledger.set_limits("ann", LIMITS, 10);
        assert_eq!(
            ledger.balance_milli("ann", 10),
            Some(-15_000),
            "a raise does not forgive debt"
        );
    }
}
