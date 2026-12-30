//! Property-based tests for [`id_sync::registry_signals`] invariants.
//!
//! Covers [`RegistryHistory::relisted`] and [`RegistryHistory::current`],
//! [`Continuity::span_seconds`] and [`Continuity::latest`], and empty-input
//! [`SignalLists::verified`] queries across arbitrary world IDs and timestamps.

use id_sync::registry_signals::{
    Continuity, ContinuityLink, HistoryEvent, HistoryState, RegistryHistory, SignalLists,
};
use proptest::prelude::*;

fn ascii_reason_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(b'a'..=b'z', 0..=16)
        .prop_map(|bytes| bytes.into_iter().map(char::from).collect())
}

fn history_state_strategy() -> impl Strategy<Value = HistoryState> {
    prop_oneof![
        (any::<u64>(), any::<u64>(), any::<u64>()).prop_map(
            |(included_at, registry_seq, announcement_seq)| HistoryState::Listed {
                included_at,
                registry_seq,
                announcement_seq,
            },
        ),
        (any::<u64>(), ascii_reason_strategy(), any::<u64>()).prop_map(
            |(removed_at, reason, registry_seq)| HistoryState::Delisted {
                removed_at,
                reason,
                registry_seq,
            },
        ),
        Just(HistoryState::Absent),
    ]
}

fn history_event_strategy() -> impl Strategy<Value = HistoryEvent> {
    (any::<u64>(), any::<u64>(), history_state_strategy()).prop_map(
        |(list_seq, published_at, state)| HistoryEvent {
            list_seq,
            published_at,
            state,
        },
    )
}

fn continuity_link_strategy() -> impl Strategy<Value = ContinuityLink> {
    (any::<u64>(), any::<u64>(), any::<u64>()).prop_map(|(seq, issued_at, expires_at)| {
        ContinuityLink {
            seq,
            issued_at,
            expires_at,
        }
    })
}

proptest! {
    #[test]
    fn registry_history_relisted_iff_delisted_precedes_listed(
        registry_key in any::<[u8; 32]>(),
        events in prop::collection::vec(history_event_strategy(), 0..=20),
    ) {
        let mut saw_delisted = false;
        let mut expected_relisted = false;
        for event in &events {
            match event.state {
                HistoryState::Delisted { .. } => {
                    saw_delisted = true;
                }
                HistoryState::Listed { .. } if saw_delisted => {
                    expected_relisted = true;
                }
                HistoryState::Listed { .. } | HistoryState::Absent => {}
            }
        }
        let expected_current = events.last().map(|event| event.state.clone());

        let history = RegistryHistory {
            registry_key,
            events,
        };
        prop_assert_eq!(history.relisted(), expected_relisted);
        prop_assert_eq!(history.current().cloned(), expected_current);
    }

    #[test]
    fn continuity_span_seconds_and_latest_match_extremes(
        links in prop::collection::vec(continuity_link_strategy(), 0..=20),
        regressions in prop::collection::vec(any::<u64>(), 0..=4),
        conflicting_seqs in prop::collection::vec(any::<u64>(), 0..=4),
    ) {
        let expected_span = match (
            links.iter().map(|link| link.issued_at).min(),
            links.iter().map(|link| link.issued_at).max(),
        ) {
            (Some(lo), Some(hi)) => hi.saturating_sub(lo),
            _ => 0,
        };
        let expected_latest = links.last().cloned();

        let continuity = Continuity {
            links,
            regressions,
            conflicting_seqs,
        };
        prop_assert_eq!(continuity.span_seconds(), expected_span);
        prop_assert_eq!(continuity.latest().cloned(), expected_latest);
    }

    #[test]
    fn empty_signal_lists_yields_empty_uncontested_world_signals(
        world_id in any::<[u8; 32]>(),
        now in any::<u64>(),
    ) {
        let Ok(verified) = SignalLists::verified(&[]) else {
            return Err(TestCaseError::fail("empty slice must verify cleanly"));
        };

        prop_assert!(verified.curators(&world_id, now).is_empty());
        prop_assert!(verified.history(&world_id).is_empty());
        let continuity = verified.continuity(&world_id);
        prop_assert_eq!(continuity.clone(), Continuity::default());
        prop_assert_eq!(continuity.span_seconds(), 0);
        prop_assert!(continuity.latest().is_none());

        let signals = verified.signals(&world_id, now);
        prop_assert_eq!(signals.world_id, world_id);
        prop_assert!(signals.curators.is_empty());
        prop_assert!(signals.history.is_empty());
        prop_assert_eq!(signals.continuity, Continuity::default());
        prop_assert!(!signals.contested);
    }
}
