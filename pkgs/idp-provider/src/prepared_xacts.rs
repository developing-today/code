//! PostgreSQL prepared-transaction alerting and preflight checks
//! (code#24957).
//!
//! Two-phase commit leaves a prepared transaction in
//! `pg_prepared_xacts` until it is committed or rolled back. A
//! prepared transaction that is never resolved blocks vacuum from
//! advancing the transaction horizon and, if its lock or xid is
//! needed, can stall the whole instance — so its age is an
//! operational alert, not a curiosity:
//!
//! * **Age alerting.** Each row's age is `now() - prepared`. Ages
//!   are assessed against warn/critical thresholds; the oldest
//!   unresolved prepared transaction is the one that pages.
//! * **Preflight.** A standby can only replay prepared transactions
//!   if its `max_prepared_transactions` is at least the primary's.
//!   A standby configured lower fails recovery the first time a
//!   prepared transaction replays, so the comparison is a preflight
//!   check: standby >= primary, checked before promotion or
//!   failover, not after.
//!
//! The module models rows and settings only; the SQL below is the
//! query an operator (or a monitoring job) runs to fill the model
//! in.

/// The monitoring query over `pg_prepared_xacts`: one row per
/// unresolved prepared transaction, with its age.
pub const PREPARED_XACTS_QUERY: &str = "SELECT transaction_id, gid, prepared, owner, database, \
     now() - prepared AS age FROM pg_prepared_xacts ORDER BY prepared";

/// One row of `pg_prepared_xacts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedXact {
    /// The transaction ID of the prepared transaction.
    pub transaction_id: u32,
    /// The global transaction identifier given to PREPARE
    /// TRANSACTION.
    pub gid: String,
    /// When the transaction was prepared, seconds since the epoch.
    pub prepared_unix: i64,
    /// The session user that prepared it.
    pub owner: String,
    /// The database it was prepared in.
    pub database: String,
}

impl PreparedXact {
    /// Age of the prepared transaction at `now_unix`
    /// (`now() - prepared`), in seconds. Never negative: a prepared
    /// timestamp in the future (clock skew) reads as age zero.
    pub fn age_seconds(&self, now_unix: i64) -> i64 {
        (now_unix - self.prepared_unix).max(0)
    }
}

/// How urgently an unresolved prepared transaction needs a human.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum AlertLevel {
    Ok,
    Warn,
    Critical,
}

/// Age thresholds, in seconds, at which a prepared transaction
/// starts warning and then pages. Defaults: warn at one hour,
/// critical at one day — a prepared transaction is expected to
/// resolve in seconds, so an hour is already anomalous.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Thresholds {
    pub warn_seconds: i64,
    pub critical_seconds: i64,
}

impl Default for Thresholds {
    fn default() -> Self {
        Thresholds {
            warn_seconds: 3_600,
            critical_seconds: 86_400,
        }
    }
}

impl Thresholds {
    /// The alert level for one age under these thresholds.
    pub fn level_for_age(&self, age_seconds: i64) -> AlertLevel {
        if age_seconds >= self.critical_seconds {
            AlertLevel::Critical
        } else if age_seconds >= self.warn_seconds {
            AlertLevel::Warn
        } else {
            AlertLevel::Ok
        }
    }
}

/// The assessment of one prepared transaction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XactAlert {
    pub gid: String,
    pub transaction_id: u32,
    pub age_seconds: i64,
    pub level: AlertLevel,
}

/// Assess every prepared transaction at `now_unix`. The result is
/// ordered oldest first — the head of the list is the transaction
/// that has been blocking the horizon the longest.
pub fn assess(xacts: &[PreparedXact], now_unix: i64, thresholds: Thresholds) -> Vec<XactAlert> {
    let mut alerts: Vec<XactAlert> = xacts
        .iter()
        .map(|x| {
            let age = x.age_seconds(now_unix);
            XactAlert {
                gid: x.gid.clone(),
                transaction_id: x.transaction_id,
                age_seconds: age,
                level: thresholds.level_for_age(age),
            }
        })
        .collect();
    alerts.sort_by(|a, b| b.age_seconds.cmp(&a.age_seconds));
    alerts
}

/// The worst alert level across a set of assessments (`Ok` when
/// there are no prepared transactions at all).
pub fn worst_level(alerts: &[XactAlert]) -> AlertLevel {
    alerts
        .iter()
        .map(|a| a.level)
        .max()
        .unwrap_or(AlertLevel::Ok)
}

/// Why a standby fails the `max_prepared_transactions` preflight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreflightError {
    /// The standby's setting is below the primary's: prepared
    /// transactions cannot replay there.
    StandbyBelowPrimary { primary: i64, standby: i64 },
}

/// Preflight: a standby must run with
/// `max_prepared_transactions` greater than or equal to the
/// primary's, or recovery fails when a prepared transaction
/// replays. Equal is sufficient.
pub fn check_preflight(
    primary_max_prepared: i64,
    standby_max_prepared: i64,
) -> Result<(), PreflightError> {
    if standby_max_prepared < primary_max_prepared {
        Err(PreflightError::StandbyBelowPrimary {
            primary: primary_max_prepared,
            standby: standby_max_prepared,
        })
    } else {
        Ok(())
    }
}

/// Whether two-phase commit is usable at all under a
/// `max_prepared_transactions` setting: zero disables PREPARE
/// TRANSACTION entirely, so age alerting on that instance can never
/// fire — and an application that prepares transactions will fail
/// at prepare time instead.
pub fn two_phase_enabled(max_prepared_transactions: i64) -> bool {
    max_prepared_transactions > 0
}
