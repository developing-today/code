//! History reads with separate content and authorization positions
//! (IDEA-0333, IDEA-0319, refs #22966).
//!
//! A history read names a content position, the cut, which is a point in
//! the retained history. Whether the reader may see it is decided against
//! the current reader policy, which is the authorization position. The two
//! move independently, and this module keeps them apart:
//!
//! - **Current rules for old content.** [`HistoryGate::open`] judges a read
//!   of any cut by the reader policy in force now, through
//!   [`ReaderPolicy::decide`]. A cut taken while the reader was a member
//!   does not carry that membership forward.
//! - **Cursors don't outlive a removal.** A [`HistoryCursor`] holds the
//!   [`Authorization`] it was opened with. Every page goes through
//!   [`ReaderPolicy::resume`], so once the removal is learned, the next
//!   page is refused, even though the cursor was valid when it was issued.
//! - **A fresh enough policy view.** A gate built from a policy view older
//!   than its bound answers [`HistoryRefusal::PolicyStale`] instead of
//!   serving from rules that may have changed.
//! - **Minimal, private refusals.** An authorized reader learns the cut it
//!   asked for, the range this host retains and why the answer cannot be
//!   built ([`HistoryRefusal::NotRetained`] or
//!   [`HistoryRefusal::PolicyStale`]). A reader without authority gets
//!   [`HistoryRefusal::Unavailable`], which carries nothing and looks the
//!   same whether the collection exists or not.

use crate::reader_policy::{
    Authorization, CollectionId, Decision, Operation, ReaderId, ReaderPolicy,
};

/// The span of content positions this host still holds, inclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetainedRange {
    /// The oldest retained position.
    pub from: u64,
    /// The newest retained position.
    pub to: u64,
}

impl RetainedRange {
    /// Whether `cut` falls inside the range.
    #[must_use]
    pub const fn holds(&self, cut: u64) -> bool {
        self.from <= cut && cut <= self.to
    }
}

/// Why a history answer could not be built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryRefusal {
    /// No answer for this reader. Carries no detail, so it reveals nothing
    /// about the collection or the cut.
    Unavailable,
    /// The reader may read, but this host no longer retains the cut.
    NotRetained {
        /// The cut the reader asked for.
        requested_cut: u64,
        /// What this host retains.
        retained: RetainedRange,
    },
    /// The reader may read, but this host's policy view is too old to
    /// serve from.
    PolicyStale {
        /// The cut the reader asked for.
        requested_cut: u64,
    },
}

/// An open history read: the cut, how far it has paged, and the
/// authorization that opened it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryCursor {
    authorization: Authorization,
    cut: u64,
    after: Option<u64>,
}

impl HistoryCursor {
    /// The cut being read.
    #[must_use]
    pub const fn cut(&self) -> u64 {
        self.cut
    }

    /// The last position already returned, if any.
    #[must_use]
    pub const fn after(&self) -> Option<u64> {
        self.after
    }

    /// The authorization's policy revision.
    #[must_use]
    pub const fn policy_revision(&self) -> u64 {
        self.authorization.revision()
    }
}

/// One page of history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryPage<T> {
    /// Items at positions after the cursor and at or before the cut, in
    /// position order.
    pub items: Vec<T>,
    /// The cursor for the next page, or `None` once the cut is exhausted.
    pub next: Option<HistoryCursor>,
}

/// The read gate for one collection's history on one host.
#[derive(Debug, Clone, Copy)]
pub struct HistoryGate<'a> {
    policy: &'a ReaderPolicy,
    collection: CollectionId,
    retained: RetainedRange,
    policy_fresh: bool,
}

impl<'a> HistoryGate<'a> {
    /// A gate over `collection`'s history. `policy_age_ms` is how old the
    /// host's policy view is, and `max_policy_age_ms` the oldest view it
    /// may serve from.
    #[must_use]
    pub const fn new(
        policy: &'a ReaderPolicy,
        collection: CollectionId,
        retained: RetainedRange,
        policy_age_ms: u64,
        max_policy_age_ms: u64,
    ) -> Self {
        Self {
            policy,
            collection,
            retained,
            policy_fresh: policy_age_ms <= max_policy_age_ms,
        }
    }

    /// Opens a read of `cut` for `reader`.
    ///
    /// # Errors
    ///
    /// [`HistoryRefusal`] as the module docs describe.
    pub fn open(&self, reader: &ReaderId, cut: u64) -> Result<HistoryCursor, HistoryRefusal> {
        let Decision::Allowed(authorization) =
            self.policy
                .decide(reader, &self.collection, Operation::ReadEvents)
        else {
            return Err(HistoryRefusal::Unavailable);
        };
        if !self.policy_fresh {
            return Err(HistoryRefusal::PolicyStale { requested_cut: cut });
        }
        if !self.retained.holds(cut) {
            return Err(HistoryRefusal::NotRetained {
                requested_cut: cut,
                retained: self.retained,
            });
        }
        Ok(HistoryCursor {
            authorization,
            cut,
            after: None,
        })
    }

    /// The next page of at most `limit` items for `reader`, from `history`,
    /// which pairs each item with its content position in ascending order.
    ///
    /// # Errors
    ///
    /// [`HistoryRefusal::Unavailable`] once the policy no longer allows the
    /// read, or the cursor belongs to another reader or collection;
    /// [`HistoryRefusal::PolicyStale`] or [`HistoryRefusal::NotRetained`]
    /// when this host can no longer serve the cut.
    pub fn page<T: Clone>(
        &self,
        reader: &ReaderId,
        cursor: &HistoryCursor,
        history: &[(u64, T)],
        limit: usize,
    ) -> Result<HistoryPage<T>, HistoryRefusal> {
        let authorization = self
            .policy
            .resume(
                &cursor.authorization,
                reader,
                &self.collection,
                Operation::ReadEvents,
            )
            .map_err(|_error| HistoryRefusal::Unavailable)?;
        if !self.policy_fresh {
            return Err(HistoryRefusal::PolicyStale {
                requested_cut: cursor.cut,
            });
        }
        if !self.retained.holds(cursor.cut) {
            return Err(HistoryRefusal::NotRetained {
                requested_cut: cursor.cut,
                retained: self.retained,
            });
        }
        let mut items = Vec::new();
        let mut last = cursor.after;
        let mut more = false;
        for (position, item) in history {
            if cursor.after.is_some_and(|after| *position <= after) {
                continue;
            }
            if *position > cursor.cut {
                break;
            }
            if items.len() == limit.max(1) {
                more = true;
                break;
            }
            items.push(item.clone());
            last = Some(*position);
        }
        let next = more.then_some(HistoryCursor {
            authorization,
            cut: cursor.cut,
            after: last,
        });
        Ok(HistoryPage { items, next })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::reader_policy::GrantChange;

    const NOTES: CollectionId = [1; 32];
    const ALICE: ReaderId = [10; 32];
    const BOB: ReaderId = [11; 32];

    fn read_events(reader: ReaderId) -> GrantChange {
        GrantChange::Grant {
            reader,
            collection: NOTES,
            operation: Operation::ReadEvents,
        }
    }

    fn policy() -> ReaderPolicy {
        ReaderPolicy::from_log(&[GrantChange::Register(NOTES), read_events(ALICE)])
    }

    fn history() -> Vec<(u64, &'static str)> {
        (1..=10).map(|n| (n, "event")).collect()
    }

    const RETAINED: RetainedRange = RetainedRange { from: 1, to: 10 };

    #[test]
    fn pages_through_a_cut_and_stops_at_it() {
        let policy = policy();
        let gate = HistoryGate::new(&policy, NOTES, RETAINED, 0, 1_000);
        let cursor = gate.open(&ALICE, 7).unwrap();
        let first = gate.page(&ALICE, &cursor, &history(), 4).unwrap();
        assert_eq!(first.items.len(), 4);
        let next = first.next.unwrap();
        assert_eq!(next.after(), Some(4));
        let second = gate.page(&ALICE, &next, &history(), 4).unwrap();
        assert_eq!(second.items.len(), 3, "positions 5 to 7, not past the cut");
        assert!(second.next.is_none());
    }

    #[test]
    fn a_cursor_from_before_removal_discloses_no_next_page() {
        let mut policy = policy();
        let cursor = {
            let gate = HistoryGate::new(&policy, NOTES, RETAINED, 0, 1_000);
            let cursor = gate.open(&ALICE, 10).unwrap();
            gate.page(&ALICE, &cursor, &history(), 3)
                .unwrap()
                .next
                .unwrap()
        };
        policy.apply(&GrantChange::Revoke {
            reader: ALICE,
            collection: NOTES,
            operation: Operation::ReadEvents,
        });
        let gate = HistoryGate::new(&policy, NOTES, RETAINED, 0, 1_000);
        assert_eq!(
            gate.page(&ALICE, &cursor, &history(), 3),
            Err(HistoryRefusal::Unavailable)
        );
    }

    #[test]
    fn unauthorized_and_unknown_look_the_same() {
        let policy = policy();
        let gate = HistoryGate::new(&policy, NOTES, RETAINED, 0, 1_000);
        let unknown = HistoryGate::new(&policy, [9; 32], RETAINED, 0, 1_000);
        assert_eq!(gate.open(&BOB, 5), Err(HistoryRefusal::Unavailable));
        assert_eq!(unknown.open(&ALICE, 5), Err(HistoryRefusal::Unavailable));
        // Even a cut outside the retained range says nothing to Bob.
        assert_eq!(gate.open(&BOB, 99), Err(HistoryRefusal::Unavailable));
    }

    #[test]
    fn authorized_readers_learn_why() {
        let policy = policy();
        let gate = HistoryGate::new(&policy, NOTES, RetainedRange { from: 5, to: 10 }, 0, 1_000);
        assert_eq!(
            gate.open(&ALICE, 2),
            Err(HistoryRefusal::NotRetained {
                requested_cut: 2,
                retained: RetainedRange { from: 5, to: 10 },
            })
        );
        let stale = HistoryGate::new(&policy, NOTES, RETAINED, 5_000, 1_000);
        assert_eq!(
            stale.open(&ALICE, 6),
            Err(HistoryRefusal::PolicyStale { requested_cut: 6 })
        );
    }

    #[test]
    fn another_reader_cannot_use_a_cursor() {
        let policy = ReaderPolicy::from_log(&[
            GrantChange::Register(NOTES),
            read_events(ALICE),
            read_events(BOB),
        ]);
        let gate = HistoryGate::new(&policy, NOTES, RETAINED, 0, 1_000);
        let cursor = gate.open(&ALICE, 10).unwrap();
        assert_eq!(
            gate.page(&BOB, &cursor, &history(), 3),
            Err(HistoryRefusal::Unavailable)
        );
    }
}
