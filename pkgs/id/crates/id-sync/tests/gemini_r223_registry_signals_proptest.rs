//! Property-based integration tests for `id_sync::registry_signals`
//! history relisting detection, continuity span invariants, and empty
//! verified list behavior (Refs #18466).

use id_sync::registry_signals::{
    Continuity, ContinuityLink, CuratorInclusion, HistoryEvent, HistoryState, RegistryHistory,
    SignalLists, WorldSignals,
};
use proptest::prelude::*;

fn state_from_tuple(kind: u8, ts: u64, reg_seq: u64, ann_seq: u64) -> HistoryState {
    match kind % 3 {
        0 => HistoryState::Listed {
            included_at: ts,
            registry_seq: reg_seq,
            announcement_seq: ann_seq,
        },
        1 => HistoryState::Delisted {
            removed_at: ts,
            reason: format!("reason-{reg_seq}"),
            registry_seq: reg_seq,
        },
        _ => HistoryState::Absent,
    }
}

proptest! {
    #[test]
    fn registry_history_relisted_iff_delisted_precedes_listed(
        registry_key in any::<[u8; 32]>(),
        raw_events in prop::collection::vec(
            (any::<u8>(), any::<u64>(), any::<u64>(), any::<u64>()),
            0..24,
        ),
    ) {
        let events: Vec<HistoryEvent> = raw_events
            .into_iter()
            .zip(0_u64..)
            .map(|((kind, ts, reg_seq, ann_seq), list_seq)| HistoryEvent {
                list_seq,
                published_at: ts,
                state: state_from_tuple(kind, ts, reg_seq, ann_seq),
            })
            .collect();

        let expected_relisted = events.iter().enumerate().any(|(i, e1)| {
            matches!(e1.state, HistoryState::Delisted { .. })
                && events[i + 1..]
                    .iter()
                    .any(|e2| matches!(e2.state, HistoryState::Listed { .. }))
        });
        let expected_current = events.last().map(|e| e.state.clone());

        let history = RegistryHistory {
            registry_key,
            events,
        };
        prop_assert_eq!(history.relisted(), expected_relisted);
        prop_assert_eq!(history.current().cloned(), expected_current);
    }

    #[test]
    fn continuity_span_seconds_matches_min_max_issued_at_and_latest(
        raw_links in prop::collection::vec((any::<u64>(), any::<u64>(), any::<u64>()), 0..24),
    ) {
        let links: Vec<ContinuityLink> = raw_links
            .into_iter()
            .map(|(seq, issued_at, expires_at)| ContinuityLink {
                seq,
                issued_at,
                expires_at,
            })
            .collect();

        let expected_span = match (
            links.iter().map(|l| l.issued_at).min(),
            links.iter().map(|l| l.issued_at).max(),
        ) {
            (Some(lo), Some(hi)) => hi - lo,
            _ => 0,
        };
        let expected_latest = links.last().cloned();

        let continuity = Continuity {
            links: links.clone(),
            regressions: Vec::new(),
            conflicting_seqs: Vec::new(),
        };
        prop_assert_eq!(continuity.span_seconds(), expected_span);
        prop_assert_eq!(continuity.latest().cloned(), expected_latest);

        let mut reversed_links = links;
        reversed_links.reverse();
        let reversed_continuity = Continuity {
            links: reversed_links,
            regressions: Vec::new(),
            conflicting_seqs: Vec::new(),
        };
        prop_assert_eq!(reversed_continuity.span_seconds(), expected_span);
    }

    #[test]
    fn default_continuity_and_empty_signal_lists_are_clean(
        world_id in any::<[u8; 32]>(),
        now in any::<u64>(),
    ) {
        let default_cont = Continuity::default();
        prop_assert!(default_cont.links.is_empty());
        prop_assert!(default_cont.regressions.is_empty());
        prop_assert!(default_cont.conflicting_seqs.is_empty());
        prop_assert_eq!(default_cont.span_seconds(), 0);
        prop_assert_eq!(default_cont.latest(), None);

        let empty = SignalLists::verified(&[])
            .map_err(|err| {
                TestCaseError::fail(format!("empty SignalLists::verified failed: {err}"))
            })?;
        prop_assert!(empty.curators(&world_id, now).is_empty());
    }

    #[test]
    fn curator_inclusion_and_world_signals_preserve_equality_and_debug(
        world_id in any::<[u8; 32]>(),
        registry_key in any::<[u8; 32]>(),
        policy in "[a-zA-Z0-9 ._-]{0,48}",
        list_seq in any::<u64>(),
        published_at in any::<u64>(),
        included_at in any::<u64>(),
        registry_seq in any::<u64>(),
        announcement_seq in any::<u64>(),
        contested in any::<bool>(),
    ) {
        let inclusion = CuratorInclusion {
            registry_key,
            policy,
            list_seq,
            published_at,
            included_at,
            registry_seq,
            announcement_seq,
        };
        let signals = WorldSignals {
            world_id,
            curators: vec![inclusion.clone()],
            history: Vec::new(),
            continuity: Continuity::default(),
            contested,
        };
        let cloned_signals = signals.clone();
        prop_assert_eq!(&cloned_signals, &signals);
        prop_assert_eq!(signals.curators.len(), 1);
        prop_assert_eq!(&signals.curators[0], &inclusion);
        let signals_debug = format!("{signals:?}");
        prop_assert!(!signals_debug.is_empty());
    }
}
