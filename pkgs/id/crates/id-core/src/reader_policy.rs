//! Reader policy for shared knowledge (#22254, IDEA-0188).
//!
//! A writer-set view decides which authors count toward a projection. It
//! is not read access control. This module is the separate reader
//! decision that the knowledge-layer design requires before shared notes
//! are allowed (`book/design/knowledge-layer.md`, "Reader policy before
//! shared notes"):
//!
//! - **One scope for the whole read.** A [`Decision`] is made for one
//!   reader, one collection and one [`Operation`]. Reading events, reading
//!   the derived index and fetching source content are three separate
//!   operations. Seeing a content id in the index never authorizes
//!   fetching that content.
//! - **Recheck when work resumes.** An [`Authorization`] is bound to the
//!   reader, the collection, the operation and the policy revision that
//!   issued it. [`ReaderPolicy::resume`] accepts it only if a fresh
//!   decision at the current revision still allows the same read. A
//!   cached authorization never extends a grant, and the revision only
//!   moves forward, so a rollback cannot make an old decision current
//!   again.
//! - **Descriptions are protected like bytes.** [`ReaderPolicy::project`]
//!   returns only rows of collections the reader may inspect. When read
//!   authority is unknown, it returns [`Projection::Unavailable`], which
//!   carries no row, label, count or error detail, instead of falling back
//!   to a broader view. A denied read and an unknown collection look the
//!   same to the reader.
//! - **The offline boundary is explicit.** A host that cannot reach
//!   current policy issues only [`Freshness::Offline`] authorizations.
//!   Those cover copies already delivered and never authorize new delivery.
//!
//! The policy is a log of [`GrantChange`]s. Two hosts that apply the
//! same log reach the same decisions, which is how a second host checks
//! the first.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Who is reading.
pub type ReaderId = [u8; 32];
/// A shared collection.
pub type CollectionId = [u8; 32];

/// What a reader asks to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Operation {
    /// Read the collection's events.
    ReadEvents,
    /// Read the derived index: rows, labels, edge ids, thumbnails.
    ReadIndex,
    /// Fetch the source content an index row names.
    FetchContent,
}

/// One change to the reader policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GrantChange {
    /// Start enforcing reader policy for a collection. Until a
    /// collection is registered, authority over it is unknown.
    Register(CollectionId),
    /// Allow a reader one operation on a collection.
    Grant {
        /// The reader.
        reader: ReaderId,
        /// The collection.
        collection: CollectionId,
        /// The operation.
        operation: Operation,
    },
    /// Take one operation back from a reader.
    Revoke {
        /// The reader.
        reader: ReaderId,
        /// The collection.
        collection: CollectionId,
        /// The operation.
        operation: Operation,
    },
}

/// Whether a host decided against current policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freshness {
    /// Decided against the current revision.
    Fresh,
    /// The host is disconnected and decided against the last revision it
    /// knew. Such an authorization covers copies already delivered only.
    Offline,
}

/// A read the policy allowed, bound to everything that decided it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Authorization {
    reader: ReaderId,
    collection: CollectionId,
    operation: Operation,
    revision: u64,
    freshness: Freshness,
}

impl Authorization {
    /// The reader it was issued to.
    #[must_use]
    pub const fn reader(&self) -> &ReaderId {
        &self.reader
    }

    /// The collection.
    #[must_use]
    pub const fn collection(&self) -> &CollectionId {
        &self.collection
    }

    /// The operation.
    #[must_use]
    pub const fn operation(&self) -> Operation {
        self.operation
    }

    /// The policy revision that issued it.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Whether it may start a new delivery: only a fresh decision may.
    #[must_use]
    pub const fn may_deliver(&self) -> bool {
        matches!(self.freshness, Freshness::Fresh)
    }
}

/// The outcome of one decision. A denied read and an unknown collection
/// carry the same nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// Allowed.
    Allowed(Authorization),
    /// Not allowed, or authority unknown. Carries no detail.
    Unavailable,
}

impl Decision {
    /// The authorization, if allowed.
    #[must_use]
    pub const fn authorization(&self) -> Option<&Authorization> {
        match self {
            Self::Allowed(authorization) => Some(authorization),
            Self::Unavailable => None,
        }
    }
}

/// Why a step was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReaderPolicyError {
    /// The authorization was issued to someone else or for something
    /// else than this step.
    WrongScope,
    /// Policy no longer allows the read; the caller must decide again.
    Stale,
    /// The host is offline, so it cannot start a new delivery.
    Offline,
    /// A policy snapshot is older than the one in force.
    Rollback,
}

impl fmt::Display for ReaderPolicyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::WrongScope => "authorization does not cover this read",
            Self::Stale => "authorization no longer holds",
            Self::Offline => "host is offline; no new delivery",
            Self::Rollback => "policy snapshot is older than the one in force",
        })
    }
}

impl std::error::Error for ReaderPolicyError {}

/// What a reader may see of a set of index rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Projection<R> {
    /// The rows the reader may inspect, in input order.
    Rows(Vec<R>),
    /// Authority is unknown for this read; nothing is returned.
    Unavailable,
}

/// The reader policy in force on one host.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReaderPolicy {
    revision: u64,
    registered: BTreeSet<CollectionId>,
    grants: BTreeMap<(ReaderId, CollectionId), BTreeSet<Operation>>,
    offline: bool,
}

impl ReaderPolicy {
    /// An empty policy: every read is unavailable.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A policy built from a change log, as a second host builds it.
    #[must_use]
    pub fn from_log(log: &[GrantChange]) -> Self {
        let mut policy = Self::new();
        for change in log {
            policy.apply(change);
        }
        policy
    }

    /// The current revision: one per change applied.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Applies one change and moves the revision forward.
    pub fn apply(&mut self, change: &GrantChange) {
        match change {
            GrantChange::Register(collection) => {
                self.registered.insert(*collection);
            }
            GrantChange::Grant {
                reader,
                collection,
                operation,
            } => {
                self.grants
                    .entry((*reader, *collection))
                    .or_default()
                    .insert(*operation);
            }
            GrantChange::Revoke {
                reader,
                collection,
                operation,
            } => {
                if let Some(operations) = self.grants.get_mut(&(*reader, *collection)) {
                    operations.remove(operation);
                }
            }
        }
        self.revision += 1;
    }

    /// Replaces this policy with `newer`, as when a host loads a policy
    /// snapshot.
    ///
    /// # Errors
    ///
    /// [`ReaderPolicyError::Rollback`] when `newer` is older than the
    /// policy in force; nothing changes.
    pub fn install(&mut self, newer: Self) -> Result<(), ReaderPolicyError> {
        if newer.revision < self.revision {
            return Err(ReaderPolicyError::Rollback);
        }
        let offline = self.offline;
        *self = newer;
        self.offline = offline;
        Ok(())
    }

    /// Marks the host as disconnected from current policy, or back.
    pub const fn set_offline(&mut self, offline: bool) {
        self.offline = offline;
    }

    fn allows(&self, reader: &ReaderId, collection: &CollectionId, operation: Operation) -> bool {
        self.registered.contains(collection)
            && self
                .grants
                .get(&(*reader, *collection))
                .is_some_and(|operations| operations.contains(&operation))
    }

    /// Decides one read.
    #[must_use]
    pub fn decide(
        &self,
        reader: &ReaderId,
        collection: &CollectionId,
        operation: Operation,
    ) -> Decision {
        if !self.allows(reader, collection, operation) {
            return Decision::Unavailable;
        }
        Decision::Allowed(Authorization {
            reader: *reader,
            collection: *collection,
            operation,
            revision: self.revision,
            freshness: if self.offline {
                Freshness::Offline
            } else {
                Freshness::Fresh
            },
        })
    }

    /// Checks `authorization` for a step by `reader` on `collection` with
    /// `operation`, as a staged fetch or a preview does when it resumes.
    /// Returns a fresh authorization at the current revision.
    ///
    /// # Errors
    ///
    /// [`ReaderPolicyError::WrongScope`] when the authorization was for
    /// another reader, collection or operation;
    /// [`ReaderPolicyError::Stale`] when current policy no longer allows
    /// it; [`ReaderPolicyError::Offline`] when this host cannot decide
    /// freshly.
    pub fn resume(
        &self,
        authorization: &Authorization,
        reader: &ReaderId,
        collection: &CollectionId,
        operation: Operation,
    ) -> Result<Authorization, ReaderPolicyError> {
        if authorization.reader != *reader
            || authorization.collection != *collection
            || authorization.operation != operation
        {
            return Err(ReaderPolicyError::WrongScope);
        }
        if self.offline {
            return Err(ReaderPolicyError::Offline);
        }
        match self.decide(reader, collection, operation) {
            Decision::Allowed(fresh) => Ok(fresh),
            Decision::Unavailable => Err(ReaderPolicyError::Stale),
        }
    }

    /// The rows of `rows` that `reader` may inspect in the index. Each row
    /// is paired with its collection. If any row's collection has no
    /// registered policy, authority is unknown and nothing is returned.
    #[must_use]
    pub fn project<R: Clone>(
        &self,
        reader: &ReaderId,
        rows: &[(CollectionId, R)],
    ) -> Projection<R> {
        if rows
            .iter()
            .any(|(collection, _)| !self.registered.contains(collection))
        {
            return Projection::Unavailable;
        }
        Projection::Rows(
            rows.iter()
                .filter(|(collection, _)| self.allows(reader, collection, Operation::ReadIndex))
                .map(|(_, row)| row.clone())
                .collect(),
        )
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    const NOTES: CollectionId = [1; 32];
    const OTHER: CollectionId = [2; 32];
    const ALICE: ReaderId = [10; 32];
    const BOB: ReaderId = [11; 32];

    fn grant(reader: ReaderId, collection: CollectionId, operation: Operation) -> GrantChange {
        GrantChange::Grant {
            reader,
            collection,
            operation,
        }
    }

    fn revoke(reader: ReaderId, collection: CollectionId, operation: Operation) -> GrantChange {
        GrantChange::Revoke {
            reader,
            collection,
            operation,
        }
    }

    fn log() -> Vec<GrantChange> {
        vec![
            GrantChange::Register(NOTES),
            grant(ALICE, NOTES, Operation::ReadIndex),
            grant(ALICE, NOTES, Operation::ReadEvents),
        ]
    }

    #[test]
    fn reader_without_a_grant_sees_nothing() {
        let policy = ReaderPolicy::from_log(&log());
        for operation in [
            Operation::ReadEvents,
            Operation::ReadIndex,
            Operation::FetchContent,
        ] {
            assert_eq!(
                policy.decide(&BOB, &NOTES, operation),
                Decision::Unavailable
            );
        }
        let rows = [(NOTES, "citation")];
        assert_eq!(policy.project(&BOB, &rows), Projection::Rows(vec![]));
    }

    #[test]
    fn citation_visible_but_content_refused() {
        let policy = ReaderPolicy::from_log(&log());
        let rows = [(NOTES, "citation")];
        assert_eq!(
            policy.project(&ALICE, &rows),
            Projection::Rows(vec!["citation"])
        );
        assert_eq!(
            policy.decide(&ALICE, &NOTES, Operation::FetchContent),
            Decision::Unavailable
        );
        let index = policy.decide(&ALICE, &NOTES, Operation::ReadIndex);
        let index = index.authorization().unwrap();
        assert_eq!(
            policy.resume(index, &ALICE, &NOTES, Operation::FetchContent),
            Err(ReaderPolicyError::WrongScope),
            "an index authorization never fetches content"
        );
    }

    #[test]
    fn preview_then_revocation_needs_a_fresh_decision() {
        let mut policy = ReaderPolicy::from_log(&log());
        let preview = policy.decide(&ALICE, &NOTES, Operation::ReadIndex);
        let preview = preview.authorization().unwrap().clone();
        policy.apply(&revoke(ALICE, NOTES, Operation::ReadIndex));
        assert_eq!(
            policy.resume(&preview, &ALICE, &NOTES, Operation::ReadIndex),
            Err(ReaderPolicyError::Stale)
        );
        // An unrelated change keeps the read allowed, at the new revision.
        let mut policy = ReaderPolicy::from_log(&log());
        policy.apply(&grant(BOB, NOTES, Operation::ReadIndex));
        let fresh = policy
            .resume(&preview, &ALICE, &NOTES, Operation::ReadIndex)
            .unwrap();
        assert!(fresh.revision() > preview.revision());
    }

    #[test]
    fn another_reader_never_reuses_a_grant() {
        let policy = ReaderPolicy::from_log(&log());
        let alice = policy.decide(&ALICE, &NOTES, Operation::ReadIndex);
        let alice = alice.authorization().unwrap();
        assert_eq!(
            policy.resume(alice, &BOB, &NOTES, Operation::ReadIndex),
            Err(ReaderPolicyError::WrongScope)
        );
        assert_eq!(
            policy.project(&BOB, &[(NOTES, "citation")]),
            Projection::Rows(vec![])
        );
    }

    #[test]
    fn unknown_authority_returns_nothing() {
        let policy = ReaderPolicy::from_log(&log());
        let rows = [(NOTES, "mine"), (OTHER, "unregistered")];
        assert_eq!(policy.project(&ALICE, &rows), Projection::Unavailable);
        assert_eq!(
            policy.decide(&ALICE, &OTHER, Operation::ReadIndex),
            Decision::Unavailable
        );
    }

    #[test]
    fn rollback_cannot_restore_an_old_decision() {
        let old = ReaderPolicy::from_log(&log());
        let mut current = old.clone();
        current.apply(&revoke(ALICE, NOTES, Operation::ReadIndex));
        assert_eq!(current.install(old), Err(ReaderPolicyError::Rollback));
        assert_eq!(
            current.decide(&ALICE, &NOTES, Operation::ReadIndex),
            Decision::Unavailable
        );
    }

    #[test]
    fn offline_host_covers_copies_but_never_delivers() {
        let mut policy = ReaderPolicy::from_log(&log());
        policy.set_offline(true);
        let decision = policy.decide(&ALICE, &NOTES, Operation::ReadIndex);
        let authorization = decision.authorization().unwrap();
        assert!(!authorization.may_deliver());
        assert_eq!(
            policy.resume(authorization, &ALICE, &NOTES, Operation::ReadIndex),
            Err(ReaderPolicyError::Offline)
        );
        policy.set_offline(false);
        let fresh = policy
            .resume(authorization, &ALICE, &NOTES, Operation::ReadIndex)
            .unwrap();
        assert!(fresh.may_deliver());
    }

    #[test]
    fn second_host_reaches_the_same_decisions() {
        let mut log = log();
        log.push(grant(BOB, NOTES, Operation::FetchContent));
        log.push(revoke(ALICE, NOTES, Operation::ReadEvents));
        let first = ReaderPolicy::from_log(&log);
        let second = ReaderPolicy::from_log(&log);
        for reader in [ALICE, BOB] {
            for collection in [NOTES, OTHER] {
                for operation in [
                    Operation::ReadEvents,
                    Operation::ReadIndex,
                    Operation::FetchContent,
                ] {
                    assert_eq!(
                        first.decide(&reader, &collection, operation),
                        second.decide(&reader, &collection, operation)
                    );
                }
            }
        }
    }
}
