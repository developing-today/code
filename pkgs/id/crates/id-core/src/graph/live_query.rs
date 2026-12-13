//! Query feeds for live graph subscriptions (`GraphSub v1`, `IDEA-0505`,
//! #21460, second slice).
//!
//! [`super::live_sub`] is the subscription core: a [`LiveSubHost`] keeps
//! one support-counted view per visibility key and turns committed
//! [`Change`]s into chained delta batches, credit-paced delivery, resume
//! and gap resets. It deliberately knows nothing about queries. This
//! module is the binding that feeds it: a [`QueryFeed`] holds one
//! conjunctive [`Query`] under one caller scope, evaluates it with
//! [`query::run`] under the caller's [`GraphReadPolicy`], and on each
//! [`QueryFeed::refresh`] commits only what changed since the last
//! evaluation.
//!
//! - **Rows.** A result row's key is its projected terms, each as
//!   canonical CBOR behind a 4-byte length ([`row_key`],
//!   [`decode_row_key`]); the value is empty, because the key already
//!   carries the row.
//! - **Supports.** Every distinct match that produces a row is one
//!   [`Support`]. A single-pattern match is the matched record's digest and
//!   index; a join's support is a BLAKE3 digest over every matched
//!   (record, index) pair in pattern order, at index 0 ([`support_of`]).
//!   Two subjects producing one projected row are two supports, so losing
//!   one is an update and losing both a retraction.
//! - **Visibility.** The view key is BLAKE3 over the caller's scope (the
//!   capability scope and writer set, already derived and verified) and
//!   the query's digest ([`query_vis_key`]), so only subscribers with the
//!   same scope and the same query share a view.
//! - **Authority changes.** When the policy's
//!   [`GraphReadPolicy::authority_generation`] moves, the feed commits the
//!   new result first and then bumps the view's policy epoch. Every
//!   subscriber of the view is gap-reset before it can read the batch
//!   that crossed the policy change, and re-snapshots the new result.
//!
//! One feed owns one view: run at most one [`QueryFeed`] per visibility
//! key on a host. Feeds with unambiguous support identities maintain only
//! matches touched by changed assertions; duplicate support identities and
//! authority changes retain the full-evaluation path. A [`FeedDriver`]
//! wires feeds to the store's commit path: the store commits each
//! assertion batch once, and the driver refreshes every registered feed
//! against the committed snapshot, so no caller hand-carries snapshots
//! from a commit to its feeds.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use super::live_sub::{self, CausalWatermark, Change, LiveSubHost, Support, VisKey};
use super::query::{self, GraphReadPolicy, Matched, Profile, Query, QueryError, Snapshot};
use super::term::Term;

const VIS_DOMAIN: &[u8] = b"id/graph-sub/v1/query-view\0";
const JOIN_DOMAIN: &[u8] = b"id/graph-sub/v1/join-support\0";

/// Why a feed could not refresh. A failed refresh commits nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeedError {
    /// Evaluating the query failed.
    Query(QueryError),
    /// The result holds more rows than the feed allows.
    TooManyRows {
        /// The feed's bound.
        limit: usize,
    },
    /// A term or row key could not be encoded or decoded.
    Encoding,
    /// The subscription host refused the commit.
    Host(live_sub::SubError),
}

impl FeedError {
    /// Stable machine-readable error class.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::Query(e) => e.class(),
            Self::TooManyRows { .. } => "too_many_rows",
            Self::Encoding => "encoding",
            Self::Host(_) => "sub_host",
        }
    }
}

impl fmt::Display for FeedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Query(e) => write!(f, "query feed: {e}"),
            Self::TooManyRows { limit } => write!(f, "result exceeds {limit} rows"),
            Self::Encoding => f.write_str("a term or row key could not be encoded"),
            Self::Host(e) => write!(f, "subscription host: {e}"),
        }
    }
}

impl std::error::Error for FeedError {}

impl From<QueryError> for FeedError {
    fn from(e: QueryError) -> Self {
        Self::Query(e)
    }
}

impl From<live_sub::SubError> for FeedError {
    fn from(e: live_sub::SubError) -> Self {
        Self::Host(e)
    }
}

/// The visibility key of `query` under a caller `scope`.
#[must_use]
pub fn query_vis_key(scope: &[u8; 32], query: &Query) -> VisKey {
    let mut hasher = blake3::Hasher::new();
    hasher.update(VIS_DOMAIN);
    hasher.update(scope);
    hasher.update(&query.digest());
    *hasher.finalize().as_bytes()
}

/// A row key: each projected term as canonical CBOR behind its 4-byte
/// big-endian length.
///
/// # Errors
///
/// [`FeedError::Encoding`] if a term cannot be encoded.
pub fn row_key(values: &[Term]) -> Result<Vec<u8>, FeedError> {
    let mut key = Vec::new();
    for term in values {
        let bytes = term.to_bytes().map_err(|_e| FeedError::Encoding)?;
        let len = u32::try_from(bytes.len()).map_err(|_e| FeedError::Encoding)?;
        key.extend_from_slice(&len.to_be_bytes());
        key.extend_from_slice(&bytes);
    }
    Ok(key)
}

/// The projected terms a [`row_key`] holds.
///
/// # Errors
///
/// [`FeedError::Encoding`] if the key is truncated or a term does not
/// decode.
pub fn decode_row_key(key: &[u8]) -> Result<Vec<Term>, FeedError> {
    let mut terms = Vec::new();
    let mut rest = key;
    while !rest.is_empty() {
        let (len, tail) = rest.split_at_checked(4).ok_or(FeedError::Encoding)?;
        let len = u32::from_be_bytes(len.try_into().map_err(|_e| FeedError::Encoding)?);
        let len = usize::try_from(len).map_err(|_e| FeedError::Encoding)?;
        let (bytes, tail) = tail.split_at_checked(len).ok_or(FeedError::Encoding)?;
        terms.push(Term::from_bytes(bytes).map_err(|_e| FeedError::Encoding)?);
        rest = tail;
    }
    Ok(terms)
}

/// The support one match contributes to its row.
#[must_use]
pub fn support_of(matched: &[Matched]) -> Support {
    if let [single] = matched {
        return Support {
            envelope: *single.record.content_id().digest(),
            index: single.index,
        };
    }
    let mut hasher = blake3::Hasher::new();
    hasher.update(JOIN_DOMAIN);
    for m in matched {
        hasher.update(m.record.content_id().digest());
        hasher.update(&m.index.to_be_bytes());
    }
    Support {
        envelope: *hasher.finalize().as_bytes(),
        index: 0,
    }
}

type Rows = BTreeMap<Vec<u8>, BTreeSet<Support>>;

/// What one [`QueryFeed::refresh`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FeedOutcome {
    /// The view's head after the commit, or `None` when nothing visible
    /// changed.
    pub head: Option<CausalWatermark>,
    /// Supports that appeared.
    pub asserted: usize,
    /// Supports that went away.
    pub withdrawn: usize,
    /// Whether the policy's authority changed, so every subscriber of the
    /// view was gap-reset.
    pub policy_reset: bool,
}

/// One query held open under one caller scope, feeding a view on a
/// [`LiveSubHost`].
#[derive(Debug, Clone)]
pub struct QueryFeed {
    query: Query,
    vis_key: VisKey,
    max_rows: usize,
    rows: Rows,
    previous_assertions: Option<Vec<query::StoredAssertion>>,
    authority: Option<u64>,
}

impl QueryFeed {
    /// A feed for `query` under `scope`, refusing results of more than
    /// `max_rows` matches. Nothing is committed until the first
    /// [`QueryFeed::refresh`].
    #[must_use]
    pub fn new(scope: &[u8; 32], query: Query, max_rows: usize) -> Self {
        let vis_key = query_vis_key(scope, &query);
        Self {
            query,
            vis_key,
            max_rows,
            rows: Rows::new(),
            previous_assertions: None,
            authority: None,
        }
    }

    /// The view key subscribers register with.
    #[must_use]
    pub const fn vis_key(&self) -> VisKey {
        self.vis_key
    }

    /// The rows as of the last refresh, keyed by [`row_key`], with how
    /// many supports each has.
    #[must_use]
    pub fn rows(&self) -> Vec<(Vec<u8>, usize)> {
        self.rows
            .iter()
            .map(|(key, supports)| (key.clone(), supports.len()))
            .collect()
    }

    /// Refreshes the query against `snapshot` under `policy` and commits
    /// the difference to the feed's view on `host`. Queries without ambiguous
    /// support identities evaluate only assertions and join matches touched
    /// since the previous refresh; authority changes use a full evaluation.
    ///
    /// # Errors
    ///
    /// [`FeedError::Query`], [`FeedError::TooManyRows`] or
    /// [`FeedError::Encoding`] before anything is committed, and
    /// [`FeedError::Host`] if the host refuses the commit.
    pub fn refresh(
        &mut self,
        snapshot: &Snapshot,
        policy: &dyn GraphReadPolicy,
        profile: &Profile,
        host: &mut LiveSubHost,
    ) -> Result<FeedOutcome, FeedError> {
        let generation = policy.authority_generation();
        let policy_reset = self.authority.is_some_and(|prev| prev != generation);
        let next = if !policy_reset && !self.query.patterns.is_empty() {
            match &self.previous_assertions {
                Some(previous)
                    if !snapshot.has_duplicate_supports()
                        && !previous_supports_are_duplicated(previous) =>
                {
                    if self.query.patterns.len() == 1 {
                        evaluate_single_pattern_delta(
                            &self.query,
                            &self.rows,
                            previous,
                            snapshot,
                            policy,
                            profile,
                            self.max_rows,
                        )?
                    } else {
                        evaluate_multi_pattern_delta(
                            &self.query,
                            &self.rows,
                            previous,
                            snapshot,
                            policy,
                            profile,
                            self.max_rows,
                        )?
                    }
                }
                Some(_) | None => evaluate(&self.query, snapshot, policy, profile, self.max_rows)?,
            }
        } else {
            evaluate(&self.query, snapshot, policy, profile, self.max_rows)?
        };
        let changes = diff(&self.rows, &next);
        let asserted = changes
            .iter()
            .filter(|c| matches!(c, Change::Assert { .. }))
            .count();
        let withdrawn = changes.len() - asserted;
        let head = host.commit(self.vis_key, changes)?;
        self.rows = next;
        self.previous_assertions = Some(snapshot.stored_assertions());
        if policy_reset {
            host.bump_policy_epoch(&self.vis_key);
        }
        self.authority = Some(generation);
        Ok(FeedOutcome {
            head,
            asserted,
            withdrawn,
            policy_reset,
        })
    }
}

/// One committed assertion's store identity: its graph, its record's
/// digest and its position in that record — the identity
/// [`Snapshot::new`](query::Snapshot::new) dedups by, so a signed record's
/// assertion slot is one store entry however often it is committed.
fn assertion_identity(assertion: &query::StoredAssertion) -> ([u8; 32], [u8; 32], u32) {
    (
        *assertion.graph.as_bytes(),
        *assertion.record.content_id().digest(),
        assertion.index,
    )
}

struct DrivenFeed {
    feed: QueryFeed,
    policy: Box<dyn GraphReadPolicy>,
    profile: Profile,
}

/// The store commit path for query feeds: one committed assertion set
/// plus every [`QueryFeed`] registered against it.
///
/// A store commits assertions in batches (records arriving, records
/// withdrawn). Today each caller had to rebuild a [`query::Snapshot`]
/// from the new set and hand it to every feed's
/// [`QueryFeed::refresh`] itself; miss one feed and its view silently
/// serves a stale frontier. The driver owns that wiring: [`commit`]
/// applies the batch to the committed set once, builds the committed
/// snapshot, and refreshes every registered feed against it, in
/// registration order.
///
/// - **Commit first, refresh second.** The batch is applied to the
///   committed set before any feed runs, and a feed's failure never
///   rolls the store back: the per-feed results are returned in
///   registration order and one feed's [`FeedError`] does not stop the
///   feeds after it. A failed refresh commits nothing to that feed's
///   view (see [`QueryFeed::refresh`]), so the feed still diffs from
///   its last good state on the next commit — no resync is owed.
/// - **Identity.** Assertions are keyed by [`assertion_identity`]:
///   committing an assertion whose slot already exists replaces the
///   stored one, and a removal matches by identity alone, whatever
///   triple the caller passes. Re-committing an identical batch is
///   therefore a no-op refresh: every outcome reports no changes.
/// - **Policy-only changes.** [`refresh_all`](Self::refresh_all) is a
///   commit of an empty batch: feeds re-evaluate under their policies
///   as they now stand, which is how an authority-generation move
///   reaches the views (a gap reset per feed whose generation moved).
///
/// One driver owns one store's feeds: run at most one driver per
/// committed set, and at most one feed per visibility key across all
/// drivers on a host, as with bare [`QueryFeed`]s.
pub struct FeedDriver {
    assertions: Vec<query::StoredAssertion>,
    feeds: Vec<DrivenFeed>,
}

impl FeedDriver {
    /// An empty committed set with no feeds.
    #[must_use]
    pub fn new() -> Self {
        Self {
            assertions: Vec::new(),
            feeds: Vec::new(),
        }
    }

    /// Registers `feed` to be refreshed on every commit, under `policy`
    /// and `profile`. Returns the feed's visibility key, the key
    /// subscribers register with on the host.
    pub fn register(
        &mut self,
        feed: QueryFeed,
        policy: Box<dyn GraphReadPolicy>,
        profile: Profile,
    ) -> VisKey {
        let vis_key = feed.vis_key();
        self.feeds.push(DrivenFeed {
            feed,
            policy,
            profile,
        });
        vis_key
    }

    /// How many feeds each commit refreshes.
    #[must_use]
    pub fn feed_count(&self) -> usize {
        self.feeds.len()
    }

    /// The registered feed holding `vis_key`, if any — for inspecting
    /// a feed's materialized rows between commits. Feeds are driven
    /// only through [`commit`](Self::commit); there is no mutable
    /// access, so a caller cannot refresh one feed out of band and
    /// leave the driver's committed state behind it.
    #[must_use]
    pub fn feed(&self, vis_key: &VisKey) -> Option<&QueryFeed> {
        self.feeds
            .iter()
            .find(|driven| driven.feed.vis_key() == *vis_key)
            .map(|driven| &driven.feed)
    }

    /// The committed assertions, in first-commit order.
    #[must_use]
    pub fn assertions(&self) -> &[query::StoredAssertion] {
        &self.assertions
    }

    /// The committed set as a query snapshot — the snapshot the next
    /// commit's feeds will diff against until it lands.
    #[must_use]
    pub fn snapshot(&self) -> query::Snapshot {
        query::Snapshot::new(self.assertions.clone())
    }

    /// Applies one store commit — `removed` assertions leave the
    /// committed set, `added` assertions enter it (replacing any
    /// assertion already holding their slot) — then refreshes every
    /// registered feed against the committed snapshot on `host`.
    ///
    /// Returns one result per registered feed, in registration order.
    /// The commit stands even when some results are errors; see the
    /// type docs for the failure semantics.
    pub fn commit(
        &mut self,
        host: &mut LiveSubHost,
        added: Vec<query::StoredAssertion>,
        removed: Vec<query::StoredAssertion>,
    ) -> Vec<Result<FeedOutcome, FeedError>> {
        if !removed.is_empty() {
            let removed: BTreeSet<_> = removed.iter().map(assertion_identity).collect();
            self.assertions
                .retain(|assertion| !removed.contains(&assertion_identity(assertion)));
        }
        for assertion in added {
            let identity = assertion_identity(&assertion);
            if let Some(slot) = self
                .assertions
                .iter_mut()
                .find(|stored| assertion_identity(stored) == identity)
            {
                *slot = assertion;
            } else {
                self.assertions.push(assertion);
            }
        }
        let snapshot = self.snapshot();
        self.feeds
            .iter_mut()
            .map(|driven| {
                driven
                    .feed
                    .refresh(&snapshot, &*driven.policy, &driven.profile, host)
            })
            .collect()
    }

    /// Refreshes every feed against the committed set as it stands —
    /// a commit with an empty batch, for when only the feeds' policies
    /// changed (an authority generation moved, a graph became readable
    /// or unreadable) and the views must catch up.
    pub fn refresh_all(&mut self, host: &mut LiveSubHost) -> Vec<Result<FeedOutcome, FeedError>> {
        self.commit(host, Vec::new(), Vec::new())
    }
}

impl Default for FeedDriver {
    fn default() -> Self {
        Self::new()
    }
}

fn previous_supports_are_duplicated(assertions: &[query::StoredAssertion]) -> bool {
    let mut seen = BTreeSet::new();
    assertions
        .iter()
        .any(|assertion| !seen.insert(assertion_support(assertion)))
}

/// Apply one-pattern assertion deltas to the materialized result.
fn evaluate_single_pattern_delta(
    query: &Query,
    current: &Rows,
    previous: &[query::StoredAssertion],
    snapshot: &Snapshot,
    policy: &dyn GraphReadPolicy,
    profile: &Profile,
    max_rows: usize,
) -> Result<Rows, FeedError> {
    let (added, removed) = snapshot.changed_assertions(previous);
    if added.is_empty() && removed.is_empty() {
        return Ok(current.clone());
    }

    // Keep polarity separate: a support's public identity is only its digest
    // and assertion index, while snapshot identity also includes its hash
    // profile and graph. A support can therefore leave one row and appear in
    // another during the same refresh.
    let added_rows = if added.is_empty() {
        Rows::new()
    } else {
        evaluate(query, &Snapshot::new(added), policy, profile, usize::MAX)?
    };
    let removed_rows = if removed.is_empty() {
        Rows::new()
    } else {
        evaluate(query, &Snapshot::new(removed), policy, profile, usize::MAX)?
    };
    let mut next = current.clone();
    for (key, supports) in removed_rows {
        let empty = if let Some(current_supports) = next.get_mut(&key) {
            for support in supports {
                current_supports.remove(&support);
            }
            current_supports.is_empty()
        } else {
            false
        };
        if empty {
            next.remove(&key);
        }
    }
    for (key, supports) in added_rows {
        next.entry(key).or_default().extend(supports);
    }

    let row_count = next.values().fold(0usize, |total, supports| {
        total.saturating_add(supports.len())
    });
    if row_count > max_rows {
        return Err(FeedError::TooManyRows { limit: max_rows });
    }
    Ok(next)
}

/// Re-evaluate only join matches touched by assertions changed in this
/// snapshot, then merge those matches into the materialized result.
fn evaluate_multi_pattern_delta(
    query: &Query,
    current: &Rows,
    previous: &[query::StoredAssertion],
    snapshot: &Snapshot,
    policy: &dyn GraphReadPolicy,
    profile: &Profile,
    max_rows: usize,
) -> Result<Rows, FeedError> {
    let (added, removed) = snapshot.changed_assertions(previous);
    if added.is_empty() && removed.is_empty() {
        return Ok(current.clone());
    }

    let previous_snapshot = Snapshot::new(previous.to_vec());
    let mut next = current.clone();
    for assertion in removed {
        let affected =
            evaluate_assertion_joins(query, &previous_snapshot, &assertion, policy, profile)?;
        remove_rows(&mut next, affected);
    }
    for assertion in added {
        let affected = evaluate_assertion_joins(query, snapshot, &assertion, policy, profile)?;
        add_rows(&mut next, affected);
    }

    let support_count = next.values().fold(0usize, |total, supports| {
        total.saturating_add(supports.len())
    });
    if support_count > max_rows {
        return Err(FeedError::TooManyRows { limit: max_rows });
    }
    Ok(next)
}

/// Find matches containing one changed assertion at a chosen pattern
/// position. The query runner seeds bindings from the assertion, restricts
/// that position by identity, and indexes earlier patterns by the bindings.
fn evaluate_assertion_joins(
    query: &Query,
    snapshot: &Snapshot,
    assertion: &query::StoredAssertion,
    policy: &dyn GraphReadPolicy,
    profile: &Profile,
) -> Result<Rows, FeedError> {
    let mut rows = Rows::new();
    for position in 0..query.patterns.len() {
        let mut paged = query.clone();
        paged.limit = Some(profile.row_ceiling);
        paged.cursor = None;

        loop {
            let page =
                query::run_with_assertion(&paged, snapshot, policy, profile, position, assertion)?;
            for row in page.rows {
                let Some(matched) = row.matched.get(position) else {
                    continue;
                };
                if matched.record != assertion.record || matched.index != assertion.index {
                    continue;
                }
                rows.entry(row_key(&row.values)?)
                    .or_default()
                    .insert(support_of(&row.matched));
            }
            match page.next_cursor {
                Some(next) if !page.complete => paged.cursor = Some(next),
                _ => break,
            }
        }
    }
    Ok(rows)
}

fn remove_rows(current: &mut Rows, removed: Rows) {
    for (key, supports) in removed {
        let empty = if let Some(current_supports) = current.get_mut(&key) {
            for support in supports {
                current_supports.remove(&support);
            }
            current_supports.is_empty()
        } else {
            false
        };
        if empty {
            current.remove(&key);
        }
    }
}

fn add_rows(current: &mut Rows, added: Rows) {
    for (key, supports) in added {
        current.entry(key).or_default().extend(supports);
    }
}

fn assertion_support(assertion: &query::StoredAssertion) -> Support {
    support_of(&[Matched {
        record: assertion.record,
        index: assertion.index,
        source_record: assertion.source_record,
    }])
}

/// Evaluate `query` to completion, collecting each row's supports.
fn evaluate(
    query: &Query,
    snapshot: &Snapshot,
    policy: &dyn GraphReadPolicy,
    profile: &Profile,
    max_rows: usize,
) -> Result<Rows, FeedError> {
    let mut paged = query.clone();
    paged.limit = Some(profile.row_ceiling);
    paged.cursor = None;
    let mut rows = Rows::new();
    let mut seen = 0usize;
    loop {
        let page = query::run(&paged, snapshot, policy, profile)?;
        seen = seen.saturating_add(page.rows.len());
        if seen > max_rows {
            return Err(FeedError::TooManyRows { limit: max_rows });
        }
        for row in page.rows {
            rows.entry(row_key(&row.values)?)
                .or_default()
                .insert(support_of(&row.matched));
        }
        match page.next_cursor {
            Some(next) if !page.complete => paged.cursor = Some(next),
            _ => return Ok(rows),
        }
    }
}

/// The changes that turn `old` into `new`: withdrawals first, then
/// assertions, each in key and support order.
fn diff(old: &Rows, new: &Rows) -> Vec<Change> {
    let empty = BTreeSet::new();
    let mut withdrawals = Vec::new();
    for (key, supports) in old {
        let kept = new.get(key).unwrap_or(&empty);
        for support in supports.difference(kept) {
            withdrawals.push(Change::Withdraw {
                key: key.clone(),
                support: *support,
            });
        }
    }
    let mut assertions = Vec::new();
    for (key, supports) in new {
        let had = old.get(key).unwrap_or(&empty);
        for support in supports.difference(had) {
            assertions.push(Change::Assert {
                key: key.clone(),
                value: Vec::new(),
                support: *support,
            });
        }
    }
    withdrawals.extend(assertions);
    withdrawals
}
