//! Admin-history byte accounting (#4633): encoded event sizes and
//! the incremental ledger over the retained history. Split out of
//! `core.rs` for the F11.10 production-line guard (#10607);
//! behaviour is unchanged.

use super::super::WorldEvent;
use std::collections::VecDeque;

/// Encoded byte size of one admin-history event, or `None` when the event
/// cannot be serialized at all. Serialization failure is deliberate in the
/// accounting below (#4633): an unserializable event counts as
/// `usize::MAX` bytes, exactly as the previous rescan-every-time helper
/// treated it, so it forces the retained history to trim rather than
/// silently occupying unaccounted space.
pub(super) fn admin_history_event_bytes(event: &WorldEvent) -> Option<usize> {
    serde_json::to_vec(event).ok().map(|bytes| bytes.len())
}

pub(super) fn admin_history_bytes<'a>(events: impl IntoIterator<Item = &'a WorldEvent>) -> usize {
    events
        .into_iter()
        .map(|event| admin_history_event_bytes(event).unwrap_or(usize::MAX))
        .fold(0usize, usize::saturating_add)
}

/// Incrementally maintained byte accounting for the retained admin history
/// (#4633). `record_admin_history` used to re-serialize every retained
/// event on every accepted event; this ledger caches each event's encoded
/// size once, when the event is recorded (or once during restore, where a
/// one-shot scan is acceptable), and maintains the running total as events
/// are pushed and trimmed, so recording is amortized O(1) in the retained
/// history size.
///
/// Invariant: `sizes` holds one entry per retained admin-history event, in
/// the same order as `WorldCore::admin_history`. A `None` entry is an event
/// that failed to serialize; while any `None` is retained,
/// [`AdminHistoryByteLedger::effective_bytes`] is `usize::MAX`, matching
/// the legacy rescan semantics.
#[derive(Debug, Default)]
pub(crate) struct AdminHistoryByteLedger {
    sizes: VecDeque<Option<usize>>,
    serializable_bytes: usize,
    unserializable: usize,
}

impl AdminHistoryByteLedger {
    /// Start tracking one newly retained event of the given encoded size.
    pub(crate) fn track(&mut self, size: Option<usize>) {
        self.sizes.push_back(size);
        match size {
            Some(bytes) => {
                self.serializable_bytes = self.serializable_bytes.saturating_add(bytes);
            }
            None => {
                self.unserializable = self.unserializable.saturating_add(1);
            }
        }
    }

    /// Stop tracking the oldest retained event (it was trimmed).
    pub(crate) fn untrack_front(&mut self) {
        if let Some(size) = self.sizes.pop_front() {
            match size {
                Some(bytes) => {
                    self.serializable_bytes = self.serializable_bytes.saturating_sub(bytes);
                }
                None => {
                    self.unserializable = self.unserializable.saturating_sub(1);
                }
            }
        }
    }

    /// The byte total the trim loop compares against the cap: the running
    /// total, or `usize::MAX` while an unserializable event is retained.
    pub(crate) fn effective_bytes(&self) -> usize {
        if self.unserializable > 0 {
            usize::MAX
        } else {
            self.serializable_bytes
        }
    }

    /// Number of events currently tracked; equals the retained history len.
    pub(crate) fn tracked(&self) -> usize {
        self.sizes.len()
    }

    /// Rebuild the ledger for a restored history with a one-shot scan.
    pub(crate) fn rebuild<'a>(events: impl IntoIterator<Item = &'a WorldEvent>) -> Self {
        let mut ledger = Self::default();
        for event in events {
            ledger.track(admin_history_event_bytes(event));
        }
        ledger
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptest_tests {
    use proptest::prelude::*;

    use super::super::WorldEventKind;
    use super::*;

    #[derive(Clone, Debug)]
    enum LedgerOp {
        Track(Option<usize>),
        UntrackFront,
    }

    fn op_strategy() -> impl Strategy<Value = LedgerOp> {
        prop_oneof![
            prop::option::of(0usize..=50_000).prop_map(LedgerOp::Track),
            Just(LedgerOp::UntrackFront),
        ]
    }

    proptest! {
        #[test]
        fn prop_ledger_matches_reference_model(ops in prop::collection::vec(op_strategy(), 0..=64)) {
            let mut ledger = AdminHistoryByteLedger::default();
            let mut model: VecDeque<Option<usize>> = VecDeque::new();

            for op in ops {
                match op {
                    LedgerOp::Track(size) => {
                        ledger.track(size);
                        model.push_back(size);
                    }
                    LedgerOp::UntrackFront => {
                        ledger.untrack_front();
                        let _ = model.pop_front();
                    }
                }
                prop_assert_eq!(ledger.tracked(), model.len());
                let expected = if model.iter().any(Option::is_none) {
                    usize::MAX
                } else {
                    model
                        .iter()
                        .flatten()
                        .copied()
                        .fold(0usize, usize::saturating_add)
                };
                prop_assert_eq!(ledger.effective_bytes(), expected);
            }
        }

        #[test]
        fn prop_untrack_front_on_empty_is_noop(pops in 0usize..=16) {
            let mut ledger = AdminHistoryByteLedger::default();
            for _ in 0..pops {
                ledger.untrack_front();
            }
            prop_assert_eq!(ledger.tracked(), 0);
            prop_assert_eq!(ledger.effective_bytes(), 0);
        }

        #[test]
        fn prop_rebuild_matches_admin_history_bytes(
            items in prop::collection::vec((1u64..10_000, 0u64..100, "[a-zA-Z0-9 ]{0,40}"), 0..=24),
        ) {
            let events: Vec<WorldEvent> = items
                .into_iter()
                .map(|(sequence, participant_id, msg)| WorldEvent {
                    sequence,
                    participant_id,
                    kind: WorldEventKind::Chat(msg),
                })
                .collect();
            let ledger = AdminHistoryByteLedger::rebuild(&events);
            prop_assert_eq!(ledger.tracked(), events.len());
            prop_assert_eq!(ledger.effective_bytes(), admin_history_bytes(&events));
        }
    }
}
