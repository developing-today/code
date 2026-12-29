//! Publisher cadence and moderator reports for threat-list feeds
//! (#22850, slices 4 and 5 of the feed protocol design).
//!
//! - [`CadencedPublisher`] decides what a feed issues on each tick: a
//!   delta when changes are queued, a snapshot once enough deltas have
//!   gone out since the last one (at most [`MAX_UNDO`], so a subscriber's
//!   fork rollback always reaches a snapshot), a heartbeat (an empty
//!   delta) when a cadence has passed with nothing to say, and nothing
//!   otherwise. A feed that keeps its cadence stays fresh for its
//!   subscribers (§3.3, §7.1).
//! - [`FeedReport`] and [`moderator_report`] state, per subscription,
//!   what a moderator should know: stale or retired, refused updates,
//!   forced advisory, a frozen fork, a needed snapshot, revocation, or a
//!   subscription that does not match its feed (§6.3, §7).
//! - [`conflicts`] lists the subjects where feeds disagreed.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;

use crate::threat_feed::{
    Entry, EntryId, FeedDelta, FeedError, FeedHead, FeedId, FeedParams, FeedSnapshot, Signed,
    Subject,
};
use crate::threat_feed_state::{
    Decision, FeedPublisher, FeedState, Fork, Liveness, MAX_UNDO, Mode, Subscription,
};

/// What one tick issued.
#[derive(Debug, Clone)]
pub enum Issued {
    /// A head with the queued changes.
    Delta(Signed<FeedHead>, FeedDelta),
    /// A head with an empty delta, to stay fresh.
    Heartbeat(Signed<FeedHead>, FeedDelta),
    /// A head with the whole set.
    Snapshot(Signed<FeedHead>, FeedSnapshot),
}

/// A feed publisher that keeps its cadence.
#[derive(Debug)]
pub struct CadencedPublisher {
    publisher: FeedPublisher,
    cadence_seconds: u64,
    snapshot_every: usize,
    last_issued_at: Option<u64>,
    deltas_since_snapshot: usize,
    adds: Vec<Entry>,
    removes: BTreeSet<EntryId>,
}

impl CadencedPublisher {
    /// A new feed under `key` that issues a snapshot after every
    /// `snapshot_every` deltas, clamped to `1..=MAX_UNDO`.
    ///
    /// # Errors
    ///
    /// What [`FeedPublisher::new`] refuses.
    pub fn new(
        key: SigningKey,
        params: FeedParams,
        snapshot_every: usize,
    ) -> Result<Self, FeedError> {
        let cadence_seconds = params.cadence_seconds;
        Ok(Self {
            publisher: FeedPublisher::new(key, params)?,
            cadence_seconds,
            snapshot_every: snapshot_every.clamp(1, MAX_UNDO),
            last_issued_at: None,
            deltas_since_snapshot: 0,
            adds: Vec::new(),
            removes: BTreeSet::new(),
        })
    }

    /// The underlying publisher, for its genesis, rotation and revocation.
    #[must_use]
    pub const fn publisher(&self) -> &FeedPublisher {
        &self.publisher
    }

    /// The underlying publisher, mutably.
    pub const fn publisher_mut(&mut self) -> &mut FeedPublisher {
        &mut self.publisher
    }

    /// Queue an entry for the next delta.
    pub fn queue_add(&mut self, entry: Entry) {
        self.adds.push(entry);
    }

    /// Queue an entry's removal for the next delta.
    pub fn queue_remove(&mut self, id: EntryId) {
        self.removes.insert(id);
    }

    /// Whether changes are waiting.
    #[must_use]
    pub fn has_pending(&self) -> bool {
        !self.adds.is_empty() || !self.removes.is_empty()
    }

    /// When the next heartbeat is due, if a head has been issued.
    #[must_use]
    pub fn heartbeat_due_at(&self) -> Option<u64> {
        self.last_issued_at
            .map(|at| at.saturating_add(self.cadence_seconds))
    }

    /// Issue what is due at `now`, or nothing.
    ///
    /// Queued changes go out first, as one delta. A snapshot goes out on
    /// the next tick once `snapshot_every` deltas have been issued since
    /// the last one. A heartbeat goes out when a full cadence has passed
    /// since the last head.
    ///
    /// # Errors
    ///
    /// What [`FeedPublisher::delta`] or [`FeedPublisher::snapshot`]
    /// refuses. Refused changes stay queued.
    pub fn tick(&mut self, now: u64) -> Result<Option<Issued>, FeedError> {
        if self.has_pending() {
            let (head, delta) = self.publisher.delta(
                self.adds.clone(),
                self.removes.iter().copied().collect(),
                now,
            )?;
            self.adds.clear();
            self.removes.clear();
            self.after_delta(now);
            return Ok(Some(Issued::Delta(head, delta)));
        }
        if self.deltas_since_snapshot >= self.snapshot_every {
            let (head, snapshot) = self.publisher.snapshot(now)?;
            self.last_issued_at = Some(now);
            self.deltas_since_snapshot = 0;
            return Ok(Some(Issued::Snapshot(head, snapshot)));
        }
        if self.heartbeat_due_at().is_none_or(|due| now >= due) {
            let (head, delta) = self.publisher.delta(Vec::new(), Vec::new(), now)?;
            self.after_delta(now);
            return Ok(Some(Issued::Heartbeat(head, delta)));
        }
        Ok(None)
    }

    const fn after_delta(&mut self, now: u64) {
        self.last_issued_at = Some(now);
        self.deltas_since_snapshot = self.deltas_since_snapshot.saturating_add(1);
    }
}

/// Something a moderator should know about one subscription.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Concern {
    /// The subscription names another feed or key than the state follows.
    Mismatched,
    /// The feed has issued no head yet.
    NoHead,
    /// Late; its entries no longer win against a fresh feed.
    Stale,
    /// Silent past retirement; nothing from it is enforced.
    Retired,
    /// Its last updates were refused.
    Suspect {
        /// Refusals in a row.
        failures: u32,
    },
    /// Three or more refusals made it advisory.
    ForcedAdvisory,
    /// Frozen on a fork until the pack decides.
    Frozen(Fork),
    /// Only a snapshot can move it on.
    NeedsSnapshot,
    /// The publisher revoked it.
    Revoked,
    /// The pack revoked it locally.
    LocallyRevoked,
}

/// A moderator's view of one subscription.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedReport {
    /// The feed.
    pub feed: FeedId,
    /// The subscription's priority.
    pub rank: u32,
    /// Whether its entries enforce now. False when advisory by choice or
    /// by force, revoked, retired, frozen, mismatched or without a head.
    pub enforcing: bool,
    /// The last applied head sequence, if any.
    pub head_seq: Option<u64>,
    /// How many entries the feed holds.
    pub entries: usize,
    /// What to look at, most serious first.
    pub concerns: Vec<Concern>,
}

/// The report for one subscription and its feed's state at `now`.
#[must_use]
pub fn feed_report(subscription: &Subscription, state: &FeedState, now: u64) -> FeedReport {
    let mut concerns = Vec::new();
    let matches =
        subscription.feed == state.feed() && subscription.author_key == state.params().author;
    if !matches {
        concerns.push(Concern::Mismatched);
    }
    if subscription.locally_revoked {
        concerns.push(Concern::LocallyRevoked);
    }
    if state.revoked_at().is_some() {
        concerns.push(Concern::Revoked);
    }
    if let Some(fork) = state.fork() {
        concerns.push(Concern::Frozen(fork));
    }
    if state.forced_advisory() {
        concerns.push(Concern::ForcedAdvisory);
    } else if state.is_suspect() {
        concerns.push(Concern::Suspect {
            failures: state.failures(),
        });
    }
    if state.needs_snapshot() {
        concerns.push(Concern::NeedsSnapshot);
    }
    let liveness = state.liveness(now);
    match liveness {
        None => concerns.push(Concern::NoHead),
        Some(Liveness::Retired) => concerns.push(Concern::Retired),
        Some(Liveness::Stale) => concerns.push(Concern::Stale),
        Some(Liveness::Fresh) => {}
    }
    let enforcing = matches
        && subscription.mode == Mode::Enforce
        && !subscription.locally_revoked
        && state.revoked_at().is_none()
        && state.fork().is_none()
        && !state.forced_advisory()
        && matches!(liveness, Some(Liveness::Fresh | Liveness::Stale));
    FeedReport {
        feed: state.feed(),
        rank: subscription.rank,
        enforcing,
        head_seq: state.last_head().map(|head| head.seq),
        entries: state.entries().count(),
        concerns,
    }
}

/// Reports for every subscription, those with concerns first, then by
/// rank, highest first.
#[must_use]
pub fn moderator_report(feeds: &[(&Subscription, &FeedState)], now: u64) -> Vec<FeedReport> {
    let mut reports: Vec<FeedReport> = feeds
        .iter()
        .map(|(subscription, state)| feed_report(subscription, state, now))
        .collect();
    reports.sort_by(|a, b| {
        a.concerns
            .is_empty()
            .cmp(&b.concerns.is_empty())
            .then_with(|| b.rank.cmp(&a.rank))
    });
    reports
}

/// The subjects whose decision had feeds disagreeing, in input order.
#[must_use]
pub fn conflicts(decisions: &[(Subject, Decision)]) -> Vec<&(Subject, Decision)> {
    decisions
        .iter()
        .filter(|(_, decision)| !decision.disagreeing.is_empty())
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::threat_feed::{Action, Reason};
    use crate::threat_feed_state::{Applied, Caps, LocalAction, LocalLists, Update, decide};

    const HOUR: u64 = 3_600;
    const T0: u64 = 1_800_000_000;

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn params(name: &str) -> FeedParams {
        FeedParams {
            author: [0; 32],
            name: name.to_owned(),
            protocol: 1,
            cadence_seconds: HOUR,
            retire_after_seconds: 30 * 24 * HOUR,
            default_ttl_seconds: 7 * 24 * HOUR,
        }
    }

    fn listing(name: &str, action: Action) -> Entry {
        Entry {
            subject: Subject::domain(name).unwrap(),
            action,
            reason: Reason::Phishing,
            evidence: vec!["report:1".to_owned()],
            exact: false,
            listed_at: T0,
            expires_at: T0 + 7 * 24 * HOUR,
        }
    }

    fn subscribe(publisher: &FeedPublisher, seed: u8) -> FeedState {
        FeedState::subscribe(
            &publisher.genesis().unwrap(),
            key(seed).verifying_key().to_bytes(),
            Caps::default(),
        )
        .unwrap()
    }

    fn subscription(publisher: &FeedPublisher, seed: u8, rank: u32) -> Subscription {
        Subscription {
            feed: publisher.feed(),
            author_key: key(seed).verifying_key().to_bytes(),
            actions: BTreeMap::from([
                (Action::Block, LocalAction::Block),
                (Action::Flag, LocalAction::Flag),
            ]),
            rank,
            mode: Mode::Enforce,
            locally_revoked: false,
        }
    }

    fn apply(state: &mut FeedState, issued: &Issued) -> Applied {
        match issued {
            Issued::Delta(head, delta) | Issued::Heartbeat(head, delta) => {
                state.apply(Update::Delta { head, delta }).unwrap()
            }
            Issued::Snapshot(head, snapshot) => {
                state.apply(Update::Snapshot { head, snapshot }).unwrap()
            }
        }
    }

    #[test]
    fn ticks_issue_changes_then_heartbeats_on_cadence() {
        let mut feed = CadencedPublisher::new(key(1), params("phish"), 1_024).unwrap();
        assert!(matches!(
            feed.tick(T0).unwrap(),
            Some(Issued::Heartbeat(..))
        ));
        assert!(feed.tick(T0 + 10).unwrap().is_none());
        feed.queue_add(listing("bad.example", Action::Block));
        assert!(matches!(
            feed.tick(T0 + 20).unwrap(),
            Some(Issued::Delta(..))
        ));
        assert!(!feed.has_pending());
        assert_eq!(feed.heartbeat_due_at(), Some(T0 + 20 + HOUR));
        assert!(feed.tick(T0 + 19 + HOUR).unwrap().is_none());
        assert!(matches!(
            feed.tick(T0 + 20 + HOUR).unwrap(),
            Some(Issued::Heartbeat(..))
        ));
        assert_eq!(feed.publisher().seq(), 3);
    }

    #[test]
    fn a_snapshot_follows_every_n_deltas_and_subscribers_converge() {
        let mut feed = CadencedPublisher::new(key(2), params("spam"), 2).unwrap();
        let mut state = subscribe(feed.publisher(), 2);
        feed.queue_add(listing("one.example", Action::Block));
        apply(&mut state, &feed.tick(T0).unwrap().unwrap());
        feed.queue_add(listing("two.example", Action::Flag));
        apply(&mut state, &feed.tick(T0 + 1).unwrap().unwrap());
        let snapshot = feed.tick(T0 + 2).unwrap().unwrap();
        assert!(matches!(snapshot, Issued::Snapshot(..)));
        assert_eq!(apply(&mut state, &snapshot), Applied::Advanced(3));
        assert_eq!(state.entries().count(), 2);
        assert!(feed.tick(T0 + 3).unwrap().is_none());
        assert_eq!(
            CadencedPublisher::new(key(3), params("x"), 0)
                .unwrap()
                .snapshot_every,
            1
        );
        assert_eq!(
            CadencedPublisher::new(key(3), params("x"), usize::MAX)
                .unwrap()
                .snapshot_every,
            MAX_UNDO
        );
    }

    #[test]
    fn a_refused_delta_keeps_its_changes_queued() {
        let mut feed = CadencedPublisher::new(key(4), params("dup"), 8).unwrap();
        let entry = listing("dup.example", Action::Block);
        feed.queue_add(entry.clone());
        feed.queue_add(entry);
        assert!(feed.tick(T0).is_err());
        assert!(feed.has_pending());
    }

    #[test]
    fn reports_name_staleness_and_mismatch_and_sort_concerns_first() {
        let mut fresh = CadencedPublisher::new(key(5), params("fresh"), 8).unwrap();
        let mut stale = CadencedPublisher::new(key(6), params("stale"), 8).unwrap();
        let mut fresh_state = subscribe(fresh.publisher(), 5);
        let mut stale_state = subscribe(stale.publisher(), 6);
        apply(
            &mut fresh_state,
            &fresh.tick(T0 + 4 * HOUR).unwrap().unwrap(),
        );
        apply(&mut stale_state, &stale.tick(T0).unwrap().unwrap());
        let fresh_sub = subscription(fresh.publisher(), 5, 1);
        let stale_sub = subscription(stale.publisher(), 6, 9);
        let reports = moderator_report(
            &[(&fresh_sub, &fresh_state), (&stale_sub, &stale_state)],
            T0 + 4 * HOUR,
        );
        assert_eq!(reports[0].feed, stale.publisher().feed());
        assert_eq!(reports[0].concerns, vec![Concern::Stale]);
        assert!(reports[0].enforcing);
        assert_eq!(reports[1].concerns, Vec::<Concern>::new());
        let wrong = subscription(stale.publisher(), 5, 1);
        let report = feed_report(&wrong, &stale_state, T0);
        assert!(report.concerns.contains(&Concern::Mismatched));
        assert!(!report.enforcing);
        let unborn = subscribe(fresh.publisher(), 5);
        assert!(
            feed_report(&fresh_sub, &unborn, T0)
                .concerns
                .contains(&Concern::NoHead)
        );
    }

    #[test]
    fn conflicts_list_only_disagreeing_decisions() {
        let mut block = CadencedPublisher::new(key(7), params("block"), 8).unwrap();
        let mut flag = CadencedPublisher::new(key(8), params("flag"), 8).unwrap();
        let mut block_state = subscribe(block.publisher(), 7);
        let mut flag_state = subscribe(flag.publisher(), 8);
        block.queue_add(listing("both.example", Action::Block));
        flag.queue_add(listing("both.example", Action::Flag));
        apply(&mut block_state, &block.tick(T0).unwrap().unwrap());
        apply(&mut flag_state, &flag.tick(T0).unwrap().unwrap());
        let block_sub = subscription(block.publisher(), 7, 1);
        let flag_sub = subscription(flag.publisher(), 8, 1);
        let feeds = [(&block_sub, &block_state), (&flag_sub, &flag_state)];
        let both = Subject::domain("both.example").unwrap();
        let other = Subject::domain("quiet.example").unwrap();
        let decisions = vec![
            (
                both.clone(),
                decide(
                    &both,
                    T0,
                    &LocalLists::default(),
                    &feeds,
                    LocalAction::Allow,
                ),
            ),
            (
                other.clone(),
                decide(
                    &other,
                    T0,
                    &LocalLists::default(),
                    &feeds,
                    LocalAction::Allow,
                ),
            ),
        ];
        let found = conflicts(&decisions);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, both);
    }
}
