//! A subscriber's view of threat-list feeds and the per-world decision
//! (#22850, slices 2 and 3 of the protocol in
//! `doc/2026-11-05T13-36-21Z_design_threat_list_feed_protocol/`).
//!
//! [`FeedState`] is one subscribed feed. [`FeedState::apply`] is the
//! validity gate of §8.2: an update is verified (signature, pinned key,
//! chain, sequence, window, delta or snapshot hash, caps, entry count and
//! set hash) and applied whole, or refused with the state untouched.
//! Refusals the feed caused mark it suspect; three in a row force its
//! subscription to advisory until a clean update (§7.2). Two validly
//! signed heads at one sequence freeze the feed at the last common head
//! until the pack picks a branch with [`FeedState::resolve_fork`].
//!
//! [`decide`] is §6: the world's local exemption and override lists
//! first, then the enforced feeds' live entries, resolved by freshness,
//! rank, strength, earliest listing and smallest id, with signed clears
//! from strictly higher-ranked feeds, and mapped through the winning
//! subscription. [`FeedPublisher`] issues the objects a subscriber
//! accepts, for publishers and tests.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;

use crate::threat_feed::{
    Action, Entry, EntryId, FeedDelta, FeedError, FeedHead, FeedId, FeedObject as _, FeedParams,
    FeedRevoke, FeedRotate, FeedSnapshot, HeadId, ObjectHash, Signed, Subject, set_hash,
};

/// How many delta undo records a feed keeps for fork rollback; the
/// protocol asks publishers for a snapshot at least this often (§8.1).
pub const MAX_UNDO: usize = 1024;

/// Pack-side volume caps (§7.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Caps {
    /// Most entries the feed may hold.
    pub max_entries: usize,
    /// Most adds one delta may carry.
    pub max_adds_per_delta: usize,
}

impl Default for Caps {
    fn default() -> Self {
        Self {
            max_entries: 100_000,
            max_adds_per_delta: 10_000,
        }
    }
}

/// How live a feed is (§7.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Liveness {
    /// Within three cadences of its last head.
    Fresh,
    /// Late: its entries still enforce but never win against a fresh feed.
    Stale,
    /// Silent past retirement: nothing from it is enforced.
    Retired,
}

/// One update for a feed.
#[derive(Debug, Clone, Copy)]
pub enum Update<'a> {
    /// A head with the delta it names.
    Delta {
        /// The signed head.
        head: &'a Signed<FeedHead>,
        /// The delta.
        delta: &'a FeedDelta,
    },
    /// A head with the snapshot it names.
    Snapshot {
        /// The signed head.
        head: &'a Signed<FeedHead>,
        /// The snapshot.
        snapshot: &'a FeedSnapshot,
    },
    /// A key rotation.
    Rotate(&'a Signed<FeedRotate>),
    /// A revocation.
    Revoke(&'a Signed<FeedRevoke>),
}

/// What an accepted update did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    /// The feed moved to this head sequence.
    Advanced(u64),
    /// The head was already applied: nothing changed.
    AlreadyApplied,
    /// The head is older than the state, which a snapshot already passed.
    Superseded,
    /// A successor key signs from the next head on.
    Rotated,
    /// The feed is revoked.
    Revoked,
}

/// The last applied head.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeadMeta {
    /// Its sequence.
    pub seq: u64,
    /// Its id.
    pub id: HeadId,
    /// When it was issued.
    pub issued_at: u64,
    /// When it stops being current.
    pub expires_at: u64,
}

/// A detected fork (§7.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fork {
    /// The sequence both heads claim.
    pub seq: u64,
    /// The head this subscriber had applied.
    pub ours: HeadId,
    /// The competing head.
    pub theirs: HeadId,
    /// Whether the state rolled back to the last common head. When it
    /// could not (the fork is older than the undo log), the state is
    /// empty and resumes only from a snapshot.
    pub rolled_back: bool,
}

#[derive(Debug, Clone)]
struct Undo {
    before: Option<HeadMeta>,
    added: Vec<EntryId>,
    removed: Vec<(EntryId, Entry)>,
}

enum Body<'a> {
    Delta(&'a FeedDelta),
    Snapshot(&'a FeedSnapshot),
}

/// A subscriber's state for one feed.
#[derive(Debug, Clone)]
pub struct FeedState {
    params: FeedParams,
    feed: FeedId,
    caps: Caps,
    keys: Vec<(u64, [u8; 32])>,
    entries: BTreeMap<EntryId, Entry>,
    heads: BTreeMap<u64, HeadId>,
    last: Option<HeadMeta>,
    undo: BTreeMap<u64, Undo>,
    failures: u32,
    fork: Option<Fork>,
    pins: BTreeMap<u64, HeadId>,
    needs_snapshot: bool,
    revoked_at: Option<u64>,
}

impl FeedState {
    /// Starts following a feed from its signed genesis, which must be
    /// signed by `pinned_key`, the key the subscription pins (§4).
    ///
    /// # Errors
    ///
    /// [`FeedError::Params`] or [`FeedError::Protocol`] for bad
    /// parameters, [`FeedError::KeyMismatch`] when the author is not the
    /// pinned key, or [`FeedError::Signature`].
    pub fn subscribe(
        genesis: &Signed<FeedParams>,
        pinned_key: [u8; 32],
        caps: Caps,
    ) -> Result<Self, FeedError> {
        genesis.body.check()?;
        if genesis.body.author != pinned_key {
            return Err(FeedError::KeyMismatch);
        }
        genesis.verify(&pinned_key)?;
        Ok(Self {
            feed: genesis.body.feed_id()?,
            params: genesis.body.clone(),
            caps,
            keys: vec![(1, pinned_key)],
            entries: BTreeMap::new(),
            heads: BTreeMap::new(),
            last: None,
            undo: BTreeMap::new(),
            failures: 0,
            fork: None,
            pins: BTreeMap::new(),
            needs_snapshot: false,
            revoked_at: None,
        })
    }

    /// The feed id.
    #[must_use]
    pub const fn feed(&self) -> FeedId {
        self.feed
    }

    /// The genesis parameters.
    #[must_use]
    pub const fn params(&self) -> &FeedParams {
        &self.params
    }

    /// The last applied head, if any.
    #[must_use]
    pub const fn last_head(&self) -> Option<HeadMeta> {
        self.last
    }

    /// The effective entry set.
    pub fn entries(&self) -> impl Iterator<Item = (&EntryId, &Entry)> {
        self.entries.iter()
    }

    /// [`set_hash`] of the effective entry set.
    #[must_use]
    pub fn current_set_hash(&self) -> [u8; 32] {
        set_hash(self.entries.keys())
    }

    /// Consecutive refused updates the feed caused.
    #[must_use]
    pub const fn failures(&self) -> u32 {
        self.failures
    }

    /// Whether the last update the feed sent was refused.
    #[must_use]
    pub const fn is_suspect(&self) -> bool {
        self.failures > 0
    }

    /// Whether three or more refusals in a row force the subscription to
    /// advisory (§7.2).
    #[must_use]
    pub const fn forced_advisory(&self) -> bool {
        self.failures >= 3
    }

    /// The unresolved fork, if the feed is frozen.
    #[must_use]
    pub const fn fork(&self) -> Option<Fork> {
        self.fork
    }

    /// The sequence a revocation took effect at, if revoked.
    #[must_use]
    pub const fn revoked_at(&self) -> Option<u64> {
        self.revoked_at
    }

    /// Whether only a snapshot can move the state on.
    #[must_use]
    pub const fn needs_snapshot(&self) -> bool {
        self.needs_snapshot
    }

    /// The key that must sign the head at `seq`.
    #[must_use]
    pub fn key_for(&self, seq: u64) -> [u8; 32] {
        self.keys
            .iter()
            .rev()
            .find(|(from, _)| *from <= seq)
            .map_or(self.params.author, |(_, key)| *key)
    }

    /// How live the feed is at `now`; none before its first head.
    #[must_use]
    pub fn liveness(&self, now: u64) -> Option<Liveness> {
        let last = self.last?;
        let age = now.saturating_sub(last.issued_at);
        let retire = self.params.retire_after_seconds;
        if age > retire || now > last.expires_at.saturating_add(retire) {
            Some(Liveness::Retired)
        } else if age > self.params.cadence_seconds.saturating_mul(3) {
            Some(Liveness::Stale)
        } else {
            Some(Liveness::Fresh)
        }
    }

    /// Applies one update whole, or refuses it and keeps the state.
    ///
    /// # Errors
    ///
    /// The [`FeedError`] that refused the update.
    pub fn apply(&mut self, update: Update<'_>) -> Result<Applied, FeedError> {
        let result = self.apply_inner(update);
        match &result {
            Ok(Applied::Advanced(_) | Applied::Rotated | Applied::Revoked) => self.failures = 0,
            Ok(_) => {}
            Err(error) if error.counts_against_feed() => {
                self.failures = self.failures.saturating_add(1)
            }
            Err(_) => {}
        }
        result
    }

    /// The pack's decision on a fork: the accepted head at the forked
    /// sequence. The feed unfreezes and refuses the other branch.
    ///
    /// # Errors
    ///
    /// [`FeedError::Decision`] when there is no fork or the head is on
    /// neither branch.
    pub fn resolve_fork(&mut self, accepted: HeadId) -> Result<(), FeedError> {
        let Some(fork) = self.fork else {
            return Err(FeedError::Decision("there is no fork to resolve"));
        };
        if accepted != fork.ours && accepted != fork.theirs {
            return Err(FeedError::Decision(
                "the accepted head is on neither fork branch",
            ));
        }
        self.pins.insert(fork.seq, accepted);
        self.fork = None;
        Ok(())
    }

    fn apply_inner(&mut self, update: Update<'_>) -> Result<Applied, FeedError> {
        if self.revoked_at.is_some() {
            return Err(FeedError::Revoked);
        }
        match update {
            Update::Delta { head, delta } => self.apply_head(head, &Body::Delta(delta)),
            Update::Snapshot { head, snapshot } => self.apply_head(head, &Body::Snapshot(snapshot)),
            Update::Rotate(rotate) => self.apply_rotate(rotate),
            Update::Revoke(revoke) => self.apply_revoke(revoke),
        }
    }

    fn last_seq(&self) -> u64 {
        self.last.map_or(0, |meta| meta.seq)
    }

    fn apply_head(
        &mut self,
        head: &Signed<FeedHead>,
        body: &Body<'_>,
    ) -> Result<Applied, FeedError> {
        let fields = &head.body;
        if fields.feed != self.feed {
            return Err(FeedError::WrongFeed);
        }
        let id = head.id()?;
        if let Some(known) = self.heads.get(&fields.seq).copied() {
            if known == id {
                return Ok(Applied::AlreadyApplied);
            }
            head.verify(&self.key_for(fields.seq))?;
            return Err(self.freeze(fields.seq, known, id));
        }
        if self.fork.is_some() {
            return Err(FeedError::Frozen);
        }
        if self.pins.get(&fields.seq).is_some_and(|pin| *pin != id) {
            return Err(FeedError::ForkRejected);
        }
        let last_seq = self.last_seq();
        if fields.seq <= last_seq {
            return Ok(Applied::Superseded);
        }
        head.verify(&self.key_for(fields.seq))?;
        if fields.expires_at < fields.issued_at {
            return Err(FeedError::Window("expires before it is issued"));
        }
        if self
            .last
            .is_some_and(|last| fields.issued_at < last.issued_at)
        {
            return Err(FeedError::Window("issued before the last applied head"));
        }
        let meta = HeadMeta {
            seq: fields.seq,
            id,
            issued_at: fields.issued_at,
            expires_at: fields.expires_at,
        };
        match body {
            Body::Delta(delta) => self.apply_delta(fields, meta, delta),
            Body::Snapshot(snapshot) => self.apply_snapshot(fields, meta, snapshot),
        }
    }

    fn apply_delta(
        &mut self,
        fields: &FeedHead,
        meta: HeadMeta,
        delta: &FeedDelta,
    ) -> Result<Applied, FeedError> {
        if self.needs_snapshot {
            return Err(FeedError::NeedsSnapshot);
        }
        let expected = self.last_seq().saturating_add(1);
        if fields.seq != expected {
            return Err(FeedError::SeqGap {
                expected,
                got: fields.seq,
            });
        }
        if fields.prev != self.last.map(|last| last.id) {
            return Err(FeedError::ChainBroken);
        }
        if fields.delta != Some(delta.content_hash()?)
            || delta.feed != self.feed
            || delta.seq != fields.seq
        {
            return Err(FeedError::ObjectMismatch("delta"));
        }
        if delta.adds.len() > self.caps.max_adds_per_delta {
            return Err(FeedError::Cap("adds per delta"));
        }
        let mut removed = BTreeSet::new();
        for id in &delta.removes {
            if !self.entries.contains_key(id) {
                return Err(FeedError::UnknownRemoval);
            }
            if !removed.insert(*id) {
                return Err(FeedError::DuplicateEntry);
            }
        }
        let mut added = BTreeMap::new();
        for entry in &delta.adds {
            entry.check()?;
            let id = entry.id()?;
            if self.entries.contains_key(&id) || added.insert(id, entry.clone()).is_some() {
                return Err(FeedError::DuplicateEntry);
            }
        }
        let count = self.entries.len() - removed.len() + added.len();
        if count > self.caps.max_entries {
            return Err(FeedError::Cap("entries"));
        }
        if u64::try_from(count).ok() != Some(fields.entry_count) {
            return Err(FeedError::EntryCount);
        }
        let ids = self
            .entries
            .keys()
            .filter(|id| !removed.contains(*id))
            .chain(added.keys());
        if set_hash(ids) != fields.set_hash {
            return Err(FeedError::SetHash);
        }
        let mut undo = Undo {
            before: self.last,
            added: added.keys().copied().collect(),
            removed: Vec::with_capacity(removed.len()),
        };
        for id in removed {
            if let Some(entry) = self.entries.remove(&id) {
                undo.removed.push((id, entry));
            }
        }
        self.entries.extend(added);
        self.undo.insert(meta.seq, undo);
        while self.undo.len() > MAX_UNDO {
            self.undo.pop_first();
        }
        self.heads.insert(meta.seq, meta.id);
        self.last = Some(meta);
        Ok(Applied::Advanced(meta.seq))
    }

    fn apply_snapshot(
        &mut self,
        fields: &FeedHead,
        meta: HeadMeta,
        snapshot: &FeedSnapshot,
    ) -> Result<Applied, FeedError> {
        if fields.snapshot != Some(snapshot.content_hash()?)
            || snapshot.feed != self.feed
            || snapshot.seq != fields.seq
        {
            return Err(FeedError::ObjectMismatch("snapshot"));
        }
        let contiguous = fields.seq == self.last_seq().saturating_add(1);
        if contiguous && !self.needs_snapshot && fields.prev != self.last.map(|last| last.id) {
            return Err(FeedError::ChainBroken);
        }
        if snapshot.entries.len() > self.caps.max_entries {
            return Err(FeedError::Cap("entries"));
        }
        let mut entries = BTreeMap::new();
        for entry in &snapshot.entries {
            entry.check()?;
            if entries.insert(entry.id()?, entry.clone()).is_some() {
                return Err(FeedError::DuplicateEntry);
            }
        }
        if u64::try_from(entries.len()).ok() != Some(fields.entry_count) {
            return Err(FeedError::EntryCount);
        }
        if set_hash(entries.keys()) != fields.set_hash {
            return Err(FeedError::SetHash);
        }
        self.entries = entries;
        self.undo.clear();
        self.needs_snapshot = false;
        self.heads.insert(meta.seq, meta.id);
        self.last = Some(meta);
        Ok(Applied::Advanced(meta.seq))
    }

    fn freeze(&mut self, seq: u64, ours: HeadId, theirs: HeadId) -> FeedError {
        let last_seq = self.last_seq();
        let rolled_back = (seq..=last_seq).all(|step| self.undo.contains_key(&step));
        if rolled_back {
            for step in (seq..=last_seq).rev() {
                if let Some(undo) = self.undo.remove(&step) {
                    for id in &undo.added {
                        self.entries.remove(id);
                    }
                    self.entries.extend(undo.removed);
                    self.last = undo.before;
                }
            }
        } else {
            self.entries.clear();
            self.undo.clear();
            self.last = None;
            self.needs_snapshot = true;
        }
        self.heads.retain(|step, _| *step < seq);
        self.keys.retain(|(from, _)| *from <= seq);
        self.fork = Some(Fork {
            seq,
            ours,
            theirs,
            rolled_back,
        });
        FeedError::Fork(seq)
    }

    fn apply_rotate(&mut self, rotate: &Signed<FeedRotate>) -> Result<Applied, FeedError> {
        let body = &rotate.body;
        if body.feed != self.feed {
            return Err(FeedError::WrongFeed);
        }
        if self.fork.is_some() {
            return Err(FeedError::Frozen);
        }
        let last_seq = self.last_seq();
        if body.seq != last_seq || last_seq == 0 {
            return Err(FeedError::SeqGap {
                expected: last_seq,
                got: body.seq,
            });
        }
        rotate.verify(&self.key_for(body.seq))?;
        let from = body.seq.saturating_add(1);
        if let Some((_, key)) = self.keys.iter().find(|(start, _)| *start == from) {
            return if *key == body.successor {
                Ok(Applied::AlreadyApplied)
            } else {
                Err(FeedError::ChainBroken)
            };
        }
        self.keys.push((from, body.successor));
        Ok(Applied::Rotated)
    }

    fn apply_revoke(&mut self, revoke: &Signed<FeedRevoke>) -> Result<Applied, FeedError> {
        let body = &revoke.body;
        if body.feed != self.feed {
            return Err(FeedError::WrongFeed);
        }
        let last_seq = self.last_seq();
        if body.seq < last_seq {
            return Err(FeedError::SeqGap {
                expected: last_seq,
                got: body.seq,
            });
        }
        // The revocation is signed by the current key, which after a
        // rotation is the successor named for the next head.
        revoke
            .verify(&self.key_for(body.seq))
            .or_else(|_error| revoke.verify(&self.key_for(body.seq.saturating_add(1))))?;
        self.revoked_at = Some(body.seq);
        Ok(Applied::Revoked)
    }
}

/// A world's own action for a subject.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LocalAction {
    /// Let it through.
    Allow,
    /// Mark it for moderators.
    Flag,
    /// Hold it for review.
    Quarantine,
    /// Refuse it.
    Block,
}

/// Whether a subscription enforces (§5.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Entries decide outcomes.
    Enforce,
    /// Entries are shown to moderators only.
    Advisory,
}

/// A subscription in the world's moderation pack (§5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subscription {
    /// The feed.
    pub feed: FeedId,
    /// The pinned genesis author key.
    pub author_key: [u8; 32],
    /// Feed action to local action; unmapped actions become Flag.
    pub actions: BTreeMap<Action, LocalAction>,
    /// Priority among feeds; higher wins.
    pub rank: u32,
    /// Enforce or advisory.
    pub mode: Mode,
    /// The pack revoked the feed locally (§4).
    pub locally_revoked: bool,
}

impl Subscription {
    /// The local action a feed action maps to.
    #[must_use]
    pub fn mapped(&self, action: Action) -> LocalAction {
        self.actions
            .get(&action)
            .copied()
            .unwrap_or(LocalAction::Flag)
    }
}

/// A subject on a local list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalRule {
    /// The subject.
    pub subject: Subject,
    /// For a domain, only the name itself.
    pub exact: bool,
}

impl LocalRule {
    /// Whether the rule covers `subject`.
    #[must_use]
    pub fn covers(&self, subject: &Subject) -> bool {
        self.subject.covers(self.exact, subject)
    }
}

/// The world's local lists (§5), evaluated before any feed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LocalLists {
    /// Subjects no feed may act on.
    pub exemptions: Vec<LocalRule>,
    /// Subjects with a local action that replaces any feed outcome; the
    /// first covering override wins.
    pub overrides: Vec<(LocalRule, LocalAction)>,
}

/// Which §6.3 rule picked the winning entry over the runner-up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// Only one entry applied.
    Only,
    /// A fresh feed beat a stale one.
    Freshness,
    /// A higher-ranked feed.
    Rank,
    /// A stronger action at equal rank.
    Strength,
    /// The earliest listing.
    Earliest,
    /// The smallest entry id.
    SmallestId,
}

/// A feed entry that decided an outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FeedHit {
    /// The feed.
    pub feed: FeedId,
    /// The entry.
    pub entry: EntryId,
    /// The feed's head sequence at decision time.
    pub head_seq: u64,
    /// The feed's action, before mapping.
    pub action: Action,
    /// The rule that picked it.
    pub rule: Rule,
}

/// Why a decision came out as it did (§0 rule 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// A local exemption, by its index.
    Exempted(usize),
    /// A local override, by its index.
    Overridden(usize),
    /// A feed entry.
    Feed(FeedHit),
    /// No list said anything: the pack default.
    Default,
}

/// A feed entry shown to moderators but not enforced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdvisoryHit {
    /// The feed.
    pub feed: FeedId,
    /// The entry.
    pub entry: EntryId,
    /// The feed's action.
    pub action: Action,
}

/// The effective decision for one subject.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    /// What the world does.
    pub action: LocalAction,
    /// Why.
    pub why: Why,
    /// The distinct feed actions that competed, when they disagreed.
    pub disagreeing: Vec<Action>,
    /// Listings suppressed by a higher-ranked signed clear.
    pub suppressed: Vec<EntryId>,
    /// Matching entries from advisory subscriptions.
    pub advisory: Vec<AdvisoryHit>,
}

struct Candidate<'a> {
    sub: &'a Subscription,
    feed: FeedId,
    id: EntryId,
    entry: &'a Entry,
    head_seq: u64,
    fresh: bool,
}

fn compare(a: &Candidate<'_>, b: &Candidate<'_>) -> (Ordering, Rule) {
    let steps = [
        (b.fresh.cmp(&a.fresh), Rule::Freshness),
        (b.sub.rank.cmp(&a.sub.rank), Rule::Rank),
        (
            b.entry
                .enforced_action()
                .strength()
                .cmp(&a.entry.enforced_action().strength()),
            Rule::Strength,
        ),
        (a.entry.listed_at.cmp(&b.entry.listed_at), Rule::Earliest),
        (
            a.id.cmp(&b.id).then_with(|| a.feed.cmp(&b.feed)),
            Rule::SmallestId,
        ),
    ];
    steps
        .into_iter()
        .find(|(order, _)| order.is_ne())
        .unwrap_or((Ordering::Equal, Rule::SmallestId))
}

/// The §6 decision for `subject` at `now`.
///
/// `feeds` pairs each subscription with its feed's state; a pair whose
/// feed or pinned key does not match is ignored. Feeds that are revoked,
/// locally revoked, retired or without a head enforce nothing; a forced
/// advisory feed is treated as advisory. Signed clears count only from
/// fresh feeds.
#[must_use]
pub fn decide(
    subject: &Subject,
    now: u64,
    local: &LocalLists,
    feeds: &[(&Subscription, &FeedState)],
    default: LocalAction,
) -> Decision {
    let mut decision = Decision {
        action: default,
        why: Why::Default,
        disagreeing: Vec::new(),
        suppressed: Vec::new(),
        advisory: Vec::new(),
    };
    if let Some(index) = local
        .exemptions
        .iter()
        .position(|rule| rule.covers(subject))
    {
        decision.action = LocalAction::Allow;
        decision.why = Why::Exempted(index);
        return decision;
    }
    if let Some((index, (_, action))) = local
        .overrides
        .iter()
        .enumerate()
        .find(|(_, (rule, _))| rule.covers(subject))
    {
        decision.action = *action;
        decision.why = Why::Overridden(index);
        return decision;
    }
    let mut listings = Vec::new();
    let mut clears: Vec<(u32, EntryId)> = Vec::new();
    for &(sub, state) in feeds {
        if sub.feed != state.feed() || sub.author_key != state.params().author {
            continue;
        }
        let liveness = state.liveness(now);
        let (Some(head), Some(liveness)) = (state.last_head(), liveness) else {
            continue;
        };
        if sub.locally_revoked || state.revoked_at().is_some() || liveness == Liveness::Retired {
            continue;
        }
        let enforce = sub.mode == Mode::Enforce && !state.forced_advisory();
        let fresh = liveness == Liveness::Fresh;
        for (id, entry) in state.entries() {
            if !entry.live_at(now) || !entry.subject.covers(entry.exact, subject) {
                continue;
            }
            if !enforce {
                decision.advisory.push(AdvisoryHit {
                    feed: state.feed(),
                    entry: *id,
                    action: entry.enforced_action(),
                });
            } else if let Some(cleared) = entry.cleared_entry() {
                if fresh {
                    clears.push((sub.rank, cleared));
                }
            } else {
                listings.push(Candidate {
                    sub,
                    feed: state.feed(),
                    id: *id,
                    entry,
                    head_seq: head.seq,
                    fresh,
                });
            }
        }
    }
    listings.retain(|listing| {
        let cleared = clears
            .iter()
            .any(|(rank, id)| *id == listing.id && *rank > listing.sub.rank);
        if cleared {
            decision.suppressed.push(listing.id);
        }
        !cleared
    });
    listings.sort_by(|a, b| compare(a, b).0);
    let distinct: BTreeSet<Action> = listings
        .iter()
        .map(|listing| listing.entry.enforced_action())
        .collect();
    if distinct.len() > 1 {
        decision.disagreeing = distinct.into_iter().collect();
    }
    if let Some(winner) = listings.first() {
        let rule = listings
            .get(1)
            .map_or(Rule::Only, |runner_up| compare(winner, runner_up).1);
        let action = winner.entry.enforced_action();
        decision.action = winner.sub.mapped(action);
        decision.why = Why::Feed(FeedHit {
            feed: winner.feed,
            entry: winner.id,
            head_seq: winner.head_seq,
            action,
            rule,
        });
    }
    decision
}

/// Issues the objects of one feed: genesis, delta and snapshot heads,
/// rotations and revocations.
#[derive(Debug)]
pub struct FeedPublisher {
    key: SigningKey,
    params: FeedParams,
    feed: FeedId,
    entries: BTreeMap<EntryId, Entry>,
    seq: u64,
    prev: Option<HeadId>,
}

impl FeedPublisher {
    /// A new feed with `key` as its first author key; `params.author` is
    /// set from the key.
    ///
    /// # Errors
    ///
    /// [`FeedError::Params`] or [`FeedError::Protocol`] for bad
    /// parameters, or [`FeedError::Cbor`].
    pub fn new(key: SigningKey, mut params: FeedParams) -> Result<Self, FeedError> {
        params.author = key.verifying_key().to_bytes();
        params.check()?;
        Ok(Self {
            feed: params.feed_id()?,
            key,
            params,
            entries: BTreeMap::new(),
            seq: 0,
            prev: None,
        })
    }

    /// The feed id.
    #[must_use]
    pub const fn feed(&self) -> FeedId {
        self.feed
    }

    /// The last issued head sequence.
    #[must_use]
    pub const fn seq(&self) -> u64 {
        self.seq
    }

    /// The signed genesis.
    ///
    /// # Errors
    ///
    /// [`FeedError::Cbor`] if encoding fails.
    pub fn genesis(&self) -> Result<Signed<FeedParams>, FeedError> {
        Signed::sign(self.params.clone(), &self.key)
    }

    fn head(
        &mut self,
        issued_at: u64,
        snapshot: Option<ObjectHash>,
        delta: Option<ObjectHash>,
    ) -> Result<Signed<FeedHead>, FeedError> {
        let head = Signed::sign(
            FeedHead {
                feed: self.feed,
                seq: self.seq,
                prev: self.prev,
                issued_at,
                expires_at: issued_at.saturating_add(self.params.cadence_seconds.saturating_mul(3)),
                snapshot,
                delta,
                entry_count: u64::try_from(self.entries.len())
                    .map_err(|_error| FeedError::Cap("entries"))?,
                set_hash: set_hash(self.entries.keys()),
            },
            &self.key,
        )?;
        self.prev = Some(head.id()?);
        Ok(head)
    }

    /// Issues the next head with a delta adding `adds` and removing
    /// `removes`. An empty delta is a liveness heartbeat.
    ///
    /// # Errors
    ///
    /// [`FeedError::Entry`] for an invalid add, [`FeedError::DuplicateEntry`]
    /// or [`FeedError::UnknownRemoval`], or [`FeedError::Cbor`].
    pub fn delta(
        &mut self,
        adds: Vec<Entry>,
        removes: Vec<EntryId>,
        issued_at: u64,
    ) -> Result<(Signed<FeedHead>, FeedDelta), FeedError> {
        let mut next = self.entries.clone();
        for id in &removes {
            if next.remove(id).is_none() {
                return Err(FeedError::UnknownRemoval);
            }
        }
        for entry in &adds {
            entry.check()?;
            if next.insert(entry.id()?, entry.clone()).is_some() {
                return Err(FeedError::DuplicateEntry);
            }
        }
        let delta = FeedDelta {
            feed: self.feed,
            seq: self.seq.saturating_add(1),
            adds,
            removes,
        };
        self.entries = next;
        self.seq = delta.seq;
        let head = self.head(issued_at, None, Some(delta.content_hash()?))?;
        Ok((head, delta))
    }

    /// Issues the next head as a snapshot of the current set.
    ///
    /// # Errors
    ///
    /// [`FeedError::Cbor`] if encoding fails.
    pub fn snapshot(
        &mut self,
        issued_at: u64,
    ) -> Result<(Signed<FeedHead>, FeedSnapshot), FeedError> {
        self.seq = self.seq.saturating_add(1);
        let snapshot = FeedSnapshot {
            feed: self.feed,
            seq: self.seq,
            entries: self.entries.values().cloned().collect(),
        };
        let head = self.head(issued_at, Some(snapshot.content_hash()?), None)?;
        Ok((head, snapshot))
    }

    /// Hands the feed to `successor` from the next head on.
    ///
    /// # Errors
    ///
    /// [`FeedError::Cbor`] if encoding fails.
    pub fn rotate(&mut self, successor: SigningKey) -> Result<Signed<FeedRotate>, FeedError> {
        let rotate = Signed::sign(
            FeedRotate {
                feed: self.feed,
                seq: self.seq,
                successor: successor.verifying_key().to_bytes(),
            },
            &self.key,
        )?;
        self.key = successor;
        Ok(rotate)
    }

    /// Revokes the feed at the current head.
    ///
    /// # Errors
    ///
    /// [`FeedError::Cbor`] if encoding fails.
    pub fn revoke(&self) -> Result<Signed<FeedRevoke>, FeedError> {
        Signed::sign(
            FeedRevoke {
                feed: self.feed,
                seq: self.seq,
            },
            &self.key,
        )
    }
}
