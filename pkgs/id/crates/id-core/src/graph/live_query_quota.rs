//! Live-query cost charged against the holding capability's quota
//! (IDEA-0505).
//!
//! A [`super::live_query::QueryFeed`] re-evaluates a declared query on
//! every refresh and commits what changed. [`LiveCharge`] puts a price
//! on that: each refresh, and each support that appeared or went away,
//! counts against a [`LiveQuota`] over a rolling window. The refresh
//! that crosses a limit is still delivered, since its result is already
//! committed, but the feed is then paused until the window ends, and the
//! exhaustion is recorded in the same hash-chained
//! [`ExhaustionJournal`] that one-shot query budgets use, naming the
//! capability and the query.
//!
//! [`refresh_charged`] is the call a host makes instead of
//! [`super::live_query::QueryFeed::refresh`]: it refuses a paused feed
//! before evaluating anything.

use std::fmt;

use super::live_query::{FeedError, FeedOutcome, QueryFeed};
use super::live_sub::LiveSubHost;
use super::query::{GraphReadPolicy, Profile, Query, Snapshot};
use super::query_budget::{BudgetDimension, BudgetExhaustion, ExhaustionJournal};

/// What one capability may spend on one live query per window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveQuota {
    /// Refreshes per window.
    pub max_refreshes: u32,
    /// Supports asserted plus withdrawn per window.
    pub max_changes: u64,
    /// The window, in milliseconds.
    pub window_ms: u64,
}

impl LiveQuota {
    /// Whether every limit allows something.
    #[must_use]
    pub const fn is_valid(&self) -> bool {
        self.max_refreshes > 0 && self.max_changes > 0 && self.window_ms > 0
    }
}

/// Spending in the current window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LiveUsage {
    /// Refreshes so far.
    pub refreshes: u32,
    /// Changes so far.
    pub changes: u64,
}

/// Why a charged refresh did not run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiveQuotaError {
    /// The quota allows nothing.
    InvalidQuota,
    /// The feed is paused until this instant, in milliseconds.
    Paused {
        /// When the window ends.
        until_ms: u64,
    },
    /// The refresh ran and was delivered, and crossed the quota: the feed
    /// is paused from now on.
    Exhausted(Box<BudgetExhaustion>),
    /// The feed refused the refresh.
    Feed(FeedError),
}

impl fmt::Display for LiveQuotaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidQuota => {
                write!(f, "a live quota must allow at least one refresh and change")
            }
            Self::Paused { until_ms } => write!(f, "live query paused until {until_ms} ms"),
            Self::Exhausted(record) => write!(
                f,
                "live query {} exceeded its {} quota ({} of {})",
                crate::hex::hex_encode(&record.query),
                record.dimension.name(),
                record.used,
                record.limit
            ),
            Self::Feed(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for LiveQuotaError {}

/// One capability's spending on one live query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveCharge {
    capability: [u8; 32],
    query: [u8; 32],
    quota: LiveQuota,
    window_start_ms: u64,
    usage: LiveUsage,
    paused_until_ms: Option<u64>,
}

impl LiveCharge {
    /// Charge `capability` for `query` under `quota`, with the first
    /// window starting at `now_ms`.
    ///
    /// # Errors
    ///
    /// [`LiveQuotaError::InvalidQuota`] when a limit is zero.
    pub fn new(
        capability: [u8; 32],
        query: &Query,
        quota: LiveQuota,
        now_ms: u64,
    ) -> Result<Self, LiveQuotaError> {
        if !quota.is_valid() {
            return Err(LiveQuotaError::InvalidQuota);
        }
        Ok(Self {
            capability,
            query: query.digest(),
            quota,
            window_start_ms: now_ms,
            usage: LiveUsage::default(),
            paused_until_ms: None,
        })
    }

    /// Spending in the current window.
    #[must_use]
    pub const fn usage(&self) -> LiveUsage {
        self.usage
    }

    fn roll(&mut self, now_ms: u64) {
        let end = self.window_start_ms.saturating_add(self.quota.window_ms);
        if now_ms >= end {
            let windows = (now_ms - self.window_start_ms) / self.quota.window_ms;
            self.window_start_ms = self
                .window_start_ms
                .saturating_add(windows.saturating_mul(self.quota.window_ms));
            self.usage = LiveUsage::default();
            self.paused_until_ms = None;
        }
    }

    /// Whether a refresh may run at `now_ms`.
    ///
    /// # Errors
    ///
    /// [`LiveQuotaError::Paused`] until the window that crossed the quota
    /// ends.
    pub fn admit(&mut self, now_ms: u64) -> Result<(), LiveQuotaError> {
        self.roll(now_ms);
        match self.paused_until_ms {
            Some(until_ms) => Err(LiveQuotaError::Paused { until_ms }),
            None => Ok(()),
        }
    }

    /// Charge one delivered refresh.
    ///
    /// # Errors
    ///
    /// [`LiveQuotaError::Exhausted`] with the journaled record when this
    /// refresh crossed a limit. The feed is paused until the window ends.
    pub fn charge(
        &mut self,
        outcome: &FeedOutcome,
        now_ms: u64,
        journal: &mut ExhaustionJournal,
    ) -> Result<LiveUsage, LiveQuotaError> {
        self.roll(now_ms);
        let changes =
            u64::try_from(outcome.asserted.saturating_add(outcome.withdrawn)).unwrap_or(u64::MAX);
        self.usage.refreshes = self.usage.refreshes.saturating_add(1);
        self.usage.changes = self.usage.changes.saturating_add(changes);
        let crossed = if self.usage.refreshes > self.quota.max_refreshes {
            Some((
                BudgetDimension::Pages,
                u64::from(self.quota.max_refreshes),
                u64::from(self.usage.refreshes),
            ))
        } else if self.usage.changes > self.quota.max_changes {
            Some((
                BudgetDimension::Rows,
                self.quota.max_changes,
                self.usage.changes,
            ))
        } else {
            None
        };
        let Some((dimension, limit, used)) = crossed else {
            return Ok(self.usage);
        };
        self.paused_until_ms = Some(self.window_start_ms.saturating_add(self.quota.window_ms));
        Err(LiveQuotaError::Exhausted(Box::new(journal.append(
            self.capability,
            self.query,
            dimension,
            limit,
            used,
            now_ms,
        ))))
    }
}

/// Refresh `feed` under `charge`: refused while paused, charged after it
/// runs.
///
/// # Errors
///
/// [`LiveQuotaError::Paused`] before evaluating anything,
/// [`LiveQuotaError::Feed`] when the feed refuses, and
/// [`LiveQuotaError::Exhausted`] when this refresh, already delivered,
/// crossed the quota.
#[allow(clippy::too_many_arguments)]
pub fn refresh_charged(
    feed: &mut QueryFeed,
    charge: &mut LiveCharge,
    snapshot: &Snapshot,
    policy: &dyn GraphReadPolicy,
    profile: &Profile,
    host: &mut LiveSubHost,
    now_ms: u64,
    journal: &mut ExhaustionJournal,
) -> Result<FeedOutcome, LiveQuotaError> {
    charge.admit(now_ms)?;
    let outcome = feed
        .refresh(snapshot, policy, profile, host)
        .map_err(LiveQuotaError::Feed)?;
    charge.charge(&outcome, now_ms, journal)?;
    Ok(outcome)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::graph::live_sub::HostConfig;
    use crate::graph::query::{
        DisclosureProfile, StoredAssertion, TermPattern, TriplePattern, Variable,
    };
    use crate::graph::term::{Term, Triple};
    use crate::id_shape::{ContentId, HashProfile};
    use crate::signed_envelope::{EnvelopeId, LogicalGraphId};

    struct Pol;
    impl GraphReadPolicy for Pol {
        fn may_read(&self, _graph: &LogicalGraphId) -> bool {
            true
        }
        fn authority_generation(&self) -> u64 {
            1
        }
        fn disclosure_profile(&self) -> DisclosureProfile {
            DisclosureProfile::LowDisclosure
        }
    }

    fn assertion(rec: u8, subject: &str) -> StoredAssertion {
        StoredAssertion {
            record: EnvelopeId::from_content_id(ContentId::new(
                HashProfile::RawBlake3_256,
                [rec; 32],
            )),
            index: 0,
            graph: LogicalGraphId::new([1; 32]),
            triple: Triple::new(
                Term::typed(1, subject.as_bytes().to_vec()),
                Term::typed(1, b"likes".to_vec()),
                Term::typed(1, b"tea".to_vec()),
            ),
            source_record: None,
        }
    }

    fn query() -> Query {
        let s = Variable::new("s").unwrap();
        Query {
            patterns: vec![TriplePattern {
                graph: None,
                subject: Some(TermPattern::Var(s.clone())),
                predicate: None,
                object: None,
            }],
            projection: vec![s],
            limit: None,
            cursor: None,
        }
    }

    fn quota(max_refreshes: u32, max_changes: u64) -> LiveQuota {
        LiveQuota {
            max_refreshes,
            max_changes,
            window_ms: 1_000,
        }
    }

    fn outcome(asserted: usize, withdrawn: usize) -> FeedOutcome {
        FeedOutcome {
            head: None,
            asserted,
            withdrawn,
            policy_reset: false,
        }
    }

    #[test]
    fn crossing_a_limit_pauses_until_the_window_ends_and_journals_it() {
        let mut journal = ExhaustionJournal::new();
        let mut charge = LiveCharge::new([4; 32], &query(), quota(10, 3), 0).unwrap();
        assert_eq!(
            charge
                .charge(&outcome(2, 0), 10, &mut journal)
                .unwrap()
                .changes,
            2
        );
        let Err(LiveQuotaError::Exhausted(record)) =
            charge.charge(&outcome(1, 1), 20, &mut journal)
        else {
            panic!("four changes cross a quota of three");
        };
        assert_eq!(
            (record.dimension, record.limit, record.used),
            (BudgetDimension::Rows, 3, 4)
        );
        assert_eq!(record.capability, [4; 32]);
        assert_eq!(record.query, query().digest());
        assert_eq!(journal.appended(), 1);
        assert_eq!(
            charge.admit(999),
            Err(LiveQuotaError::Paused { until_ms: 1_000 })
        );
        charge.admit(1_000).unwrap();
        assert_eq!(charge.usage(), LiveUsage::default());
    }

    #[test]
    fn refreshes_count_even_when_nothing_changed() {
        let mut journal = ExhaustionJournal::new();
        let mut charge = LiveCharge::new([4; 32], &query(), quota(2, 100), 0).unwrap();
        charge.charge(&outcome(0, 0), 1, &mut journal).unwrap();
        charge.charge(&outcome(0, 0), 2, &mut journal).unwrap();
        assert!(matches!(
            charge.charge(&outcome(0, 0), 3, &mut journal),
            Err(LiveQuotaError::Exhausted(record)) if record.dimension == BudgetDimension::Pages
        ));
        // A later window, several windows on, starts clean and aligned.
        charge.admit(5_500).unwrap();
        assert_eq!(charge.window_start_ms, 5_000);
        assert_eq!(
            LiveCharge::new([4; 32], &query(), quota(0, 1), 0).unwrap_err(),
            LiveQuotaError::InvalidQuota
        );
    }

    #[test]
    fn a_paused_feed_is_not_evaluated() {
        let mut host = LiveSubHost::new(HostConfig {
            store_epoch: 1,
            retention: 16,
            ring_cap: 8,
        });
        let mut feed = QueryFeed::new(&[9; 32], query(), 100);
        let mut journal = ExhaustionJournal::new();
        let mut charge = LiveCharge::new([4; 32], &query(), quota(10, 1), 0).unwrap();
        let one = Snapshot::new(vec![assertion(1, "ana")]);
        let two = Snapshot::new(vec![assertion(1, "ana"), assertion(2, "bo")]);
        let first = refresh_charged(
            &mut feed,
            &mut charge,
            &one,
            &Pol,
            &Profile::INITIAL,
            &mut host,
            0,
            &mut journal,
        )
        .unwrap();
        assert_eq!(first.asserted, 1);
        assert!(matches!(
            refresh_charged(
                &mut feed,
                &mut charge,
                &two,
                &Pol,
                &Profile::INITIAL,
                &mut host,
                10,
                &mut journal
            ),
            Err(LiveQuotaError::Exhausted(_))
        ));
        assert_eq!(feed.rows().len(), 2, "the crossing refresh was delivered");
        let three = Snapshot::new(vec![
            assertion(1, "ana"),
            assertion(2, "bo"),
            assertion(3, "cy"),
        ]);
        assert!(matches!(
            refresh_charged(
                &mut feed,
                &mut charge,
                &three,
                &Pol,
                &Profile::INITIAL,
                &mut host,
                20,
                &mut journal
            ),
            Err(LiveQuotaError::Paused { until_ms: 1_000 })
        ));
        assert_eq!(feed.rows().len(), 2, "a paused feed is not evaluated");
    }
}
