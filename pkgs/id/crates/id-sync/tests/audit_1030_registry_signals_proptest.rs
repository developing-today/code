//! Property-based tests for `id_sync::registry_signals` invariants.
//!
//! Covers `RegistryHistory::relisted`, `RegistryHistory::current`,
//! `Continuity::span_seconds`, `Continuity::latest`, and empty-set
//! `SignalLists::verified` queries (`Refs #4406`, `Refs #25105`).

use id_sync::registry_signals::{
    Continuity, ContinuityLink, HistoryEvent, HistoryState, RegistryHistory, SignalLists,
};
use proptest::prelude::*;

fn history_state_strategy() -> impl Strategy<Value = HistoryState> {
    prop_oneof![
        (any::<u64>(), any::<u64>(), any::<u64>()).prop_map(
            |(included_at, registry_seq, announcement_seq)| HistoryState::Listed {
                included_at,
                registry_seq,
                announcement_seq,
            }
        ),
        (any::<u64>(), "[a-z0-9 _-]{0,32}", any::<u64>()).prop_map(
            |(removed_at, reason, registry_seq)| HistoryState::Delisted {
                removed_at,
                reason,
                registry_seq,
            }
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
    fn proptest_registry_history_relisted_matches_spec(
        registry_key in any::<[u8; 32]>(),
        events in prop::collection::vec(history_event_strategy(), 0..24),
    ) {
        let history = RegistryHistory {
            registry_key,
            events: events.clone(),
        };

        let expected_relisted = events.iter().enumerate().any(|(i, earlier)| {
            matches!(earlier.state, HistoryState::Delisted { .. })
                && events
                    .iter()
                    .skip(i + 1)
                    .any(|later| matches!(later.state, HistoryState::Listed { .. }))
        });

        prop_assert_eq!(history.relisted(), expected_relisted);
        prop_assert_eq!(history.current(), events.last().map(|ev| &ev.state));
    }

    #[test]
    fn proptest_registry_history_relisted_monotonic_and_absent_neutral(
        registry_key in any::<[u8; 32]>(),
        events in prop::collection::vec(history_event_strategy(), 0..20),
        extra in history_event_strategy(),
        absent_seq in any::<u64>(),
        absent_at in any::<u64>(),
    ) {
        let before = RegistryHistory {
            registry_key,
            events: events.clone(),
        };
        let was_relisted = before.relisted();

        let mut with_extra_events = events.clone();
        with_extra_events.push(extra);
        let after_extra = RegistryHistory {
            registry_key,
            events: with_extra_events,
        };
        if was_relisted {
            prop_assert!(after_extra.relisted());
        }

        let mut with_absent_events = events;
        with_absent_events.push(HistoryEvent {
            list_seq: absent_seq,
            published_at: absent_at,
            state: HistoryState::Absent,
        });
        let after_absent = RegistryHistory {
            registry_key,
            events: with_absent_events,
        };
        prop_assert_eq!(after_absent.relisted(), was_relisted);
        prop_assert_eq!(after_absent.current(), Some(&HistoryState::Absent));
    }

    #[test]
    fn proptest_continuity_span_seconds_bounds_and_permutation_invariance(
        links in prop::collection::vec(continuity_link_strategy(), 0..32),
    ) {
        let continuity = Continuity {
            links: links.clone(),
            regressions: Vec::new(),
            conflicting_seqs: Vec::new(),
        };

        let min_issued = links.iter().map(|l| l.issued_at).min();
        let max_issued = links.iter().map(|l| l.issued_at).max();
        let expected_span = match (min_issued, max_issued) {
            (Some(lo), Some(hi)) => hi - lo,
            _ => 0,
        };

        prop_assert_eq!(continuity.span_seconds(), expected_span);
        prop_assert_eq!(continuity.latest(), links.last());

        let mut reversed_links = links;
        reversed_links.reverse();
        let reversed = Continuity {
            links: reversed_links,
            regressions: Vec::new(),
            conflicting_seqs: Vec::new(),
        };
        prop_assert_eq!(reversed.span_seconds(), expected_span);
    }

    #[test]
    fn proptest_continuity_extreme_u64_span_without_overflow(
        seq_a in any::<u64>(),
        seq_b in any::<u64>(),
        exp_a in any::<u64>(),
        exp_b in any::<u64>(),
    ) {
        let full_span = Continuity {
            links: vec![
                ContinuityLink {
                    seq: seq_a,
                    issued_at: u64::MAX,
                    expires_at: exp_a,
                },
                ContinuityLink {
                    seq: seq_b,
                    issued_at: 0,
                    expires_at: exp_b,
                },
            ],
            regressions: Vec::new(),
            conflicting_seqs: Vec::new(),
        };
        prop_assert_eq!(full_span.span_seconds(), u64::MAX);
        let empty_continuity = Continuity::default();
        prop_assert_eq!(empty_continuity.span_seconds(), 0);
        prop_assert_eq!(empty_continuity.latest(), None);
    }

    #[test]
    fn proptest_signal_lists_verified_empty_slice_invariants(
        world_id in any::<[u8; 32]>(),
        now in any::<u64>(),
    ) {
        let lists = SignalLists::verified(&[])
            .map_err(|err| TestCaseError::fail(format!("empty SignalLists::verified failed: {err}")))?;

        prop_assert!(lists.curators(&world_id, now).is_empty());
        prop_assert!(lists.history(&world_id).is_empty());
        prop_assert_eq!(lists.continuity(&world_id), Continuity::default());

        let signals = lists.signals(&world_id, now);
        prop_assert_eq!(signals.world_id, world_id);
        prop_assert!(signals.curators.is_empty());
        prop_assert!(signals.history.is_empty());
        prop_assert_eq!(signals.continuity, Continuity::default());
        prop_assert!(!signals.contested);
    }
}
