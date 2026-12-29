//! Property-based tests for `id_sync::fanout_answer` (#11414, #4406, #20785).
//!
//! Verifies federated query fan-out answer envelope invariants:
//! - Exact partition of `HopStatus` into answer, policy exclusion, and
//!   partial-leaving outcomes.
//! - V1 local-only JSON compatibility (omitting completeness, provenance, and
//!   unanswered_peers when no remotes are planned) and JSON round-trip.
//! - Deadline enforcement (`at >= deadline` drops response and records
//!   `Timeout` at `deadline`) and collector error paths (`DuplicatePeer`,
//!   `UnknownPeer`, `AlreadyRecorded`, `StatusNeedsResponse`).
//! - `finish()` vs `finish_at_limit()` completeness and provenance invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::fanout_answer::{Completeness, FanoutAnswer, FanoutCollector, FanoutError, HopStatus};
use proptest::prelude::*;

const ALL_STATUSES: [HopStatus; 9] = [
    HopStatus::Answered,
    HopStatus::Empty,
    HopStatus::NotPermitted,
    HopStatus::Ineligible,
    HopStatus::Timeout,
    HopStatus::Unavailable,
    HopStatus::Refused,
    HopStatus::BudgetExhausted,
    HopStatus::ResultEvicted,
];

fn arb_hop_status() -> impl Strategy<Value = HopStatus> {
    prop::sample::select(&ALL_STATUSES[..])
}

fn arb_non_answer_status() -> impl Strategy<Value = HopStatus> {
    prop_oneof![
        Just(HopStatus::NotPermitted),
        Just(HopStatus::Ineligible),
        Just(HopStatus::Timeout),
        Just(HopStatus::Unavailable),
        Just(HopStatus::Refused),
        Just(HopStatus::BudgetExhausted),
        Just(HopStatus::ResultEvicted),
    ]
}

#[derive(Clone, Debug)]
enum RemoteAction {
    Answer {
        results: Vec<u32>,
        sig: String,
        receipt: Option<String>,
        at: u64,
    },
    Status {
        status: HopStatus,
        at: u64,
    },
    Unrecorded,
}

fn arb_remote_action() -> impl Strategy<Value = RemoteAction> {
    prop_oneof![
        (
            prop::collection::vec(any::<u32>(), 0..4),
            "[a-z0-9]{1,8}",
            prop::option::of("[a-f0-9]{4,8}"),
            prop_oneof![0_u64..=2000, Just(u64::MAX)],
        )
            .prop_map(|(results, sig, receipt, at)| RemoteAction::Answer {
                results,
                sig,
                receipt,
                at,
            }),
        (
            arb_non_answer_status(),
            prop_oneof![0_u64..=2000, Just(u64::MAX)]
        )
            .prop_map(|(status, at)| RemoteAction::Status { status, at }),
        Just(RemoteAction::Unrecorded),
    ]
}

proptest! {
    /// Every `HopStatus` variant satisfies exactly one of `is_answer`,
    /// `is_policy_exclusion`, or `leaves_partial`, and round-trips via JSON.
    #[test]
    fn hop_status_partition_and_serde_roundtrip(status in arb_hop_status()) {
        let flags = [
            status.is_answer(),
            status.is_policy_exclusion(),
            status.leaves_partial(),
        ];
        let count = flags.into_iter().filter(|&b| b).count();
        prop_assert_eq!(count, 1);

        let json = serde_json::to_string(&status).unwrap();
        let decoded: HopStatus = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, status);
    }

    /// With no planned remotes, both `finish` and `finish_at_limit` produce
    /// the v1 local-only shape omitting the three fan-out fields on the wire.
    #[test]
    fn local_only_answer_v1_wire_compat(
        local_results in prop::collection::vec(any::<u32>(), 0..8),
        local_at in any::<u64>(),
        deadline in any::<u64>(),
        at_limit in any::<bool>(),
    ) {
        let collector = FanoutCollector::new(
            "local".to_owned(),
            local_results.clone(),
            local_at,
            deadline,
        );
        let answer = if at_limit {
            collector.finish_at_limit()
        } else {
            collector.finish()
        };

        prop_assert_eq!(&answer.results, &local_results);
        prop_assert_eq!(answer.completeness, None);
        prop_assert!(answer.provenance.is_empty());
        prop_assert!(answer.unanswered_peers.is_empty());

        let value = serde_json::to_value(&answer).unwrap();
        let obj = value.as_object().unwrap();
        prop_assert_eq!(obj.len(), 1);
        prop_assert!(obj.contains_key("results"));

        let decoded: FanoutAnswer<u32> = serde_json::from_value(value).unwrap();
        prop_assert_eq!(decoded, answer);
    }

    /// Collector state machine invariants across random planned remotes,
    /// answers, statuses, deadlines, and `finish` vs `finish_at_limit`.
    #[test]
    fn collector_invariants_and_json_roundtrip(
        local_results in prop::collection::vec(any::<u32>(), 0..4),
        local_at in 0_u64..=1000,
        deadline in prop_oneof![Just(0_u64), 1_u64..=1500, Just(u64::MAX)],
        actions in prop::collection::vec(arb_remote_action(), 1..12),
        at_limit in any::<bool>(),
    ) {
        let mut collector = FanoutCollector::new(
            "origin".to_owned(),
            local_results.clone(),
            local_at,
            deadline,
        );

        let mut expected_results = local_results.clone();
        let mut expected_unanswered = Vec::new();
        let mut expected_remote_hops = 0_usize;

        for (idx, action) in actions.iter().enumerate() {
            let peer = format!("peer-{idx}");
            let path = vec!["origin".to_owned(), peer.clone()];
            prop_assert_eq!(collector.plan(&peer, path.clone()), Ok(()));
            // Planning the same peer again always returns DuplicatePeer.
            prop_assert_eq!(
                collector.plan(&peer, path),
                Err(FanoutError::DuplicatePeer(peer.clone()))
            );

            match action {
                RemoteAction::Answer {
                    results,
                    sig,
                    receipt,
                    at,
                } => {
                    prop_assert_eq!(
                        collector.record_answer(
                            &peer,
                            results.clone(),
                            sig.clone(),
                            receipt.clone(),
                            *at,
                        ),
                        Ok(())
                    );
                    // Recording again is rejected with AlreadyRecorded.
                    prop_assert_eq!(
                        collector.record_status(&peer, HopStatus::Refused, *at),
                        Err(FanoutError::AlreadyRecorded(peer.clone()))
                    );
                    expected_remote_hops += 1;
                    if *at >= deadline {
                        expected_unanswered.push(peer);
                    } else {
                        expected_results.extend(results.iter().copied());
                    }
                }
                RemoteAction::Status { status, at } => {
                    prop_assert_eq!(collector.record_status(&peer, *status, *at), Ok(()));
                    prop_assert_eq!(
                        collector.record_answer(&peer, Vec::new(), "s".to_owned(), None, *at),
                        Err(FanoutError::AlreadyRecorded(peer.clone()))
                    );
                    expected_remote_hops += 1;
                    if status.leaves_partial() {
                        expected_unanswered.push(peer);
                    }
                }
                RemoteAction::Unrecorded => {
                    if !at_limit {
                        expected_remote_hops += 1;
                        expected_unanswered.push(peer);
                    }
                }
            }
        }

        // Error paths on unknown peers and answer statuses via record_status.
        prop_assert_eq!(
            collector.record_status("unknown-peer", HopStatus::Unavailable, 0),
            Err(FanoutError::UnknownPeer("unknown-peer".to_owned()))
        );
        prop_assert_eq!(
            collector.record_status("peer-0", HopStatus::Answered, 0),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );
        prop_assert_eq!(
            collector.record_status("peer-0", HopStatus::Empty, 0),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
        );

        let answer = if at_limit {
            collector.finish_at_limit()
        } else {
            collector.finish()
        };

        prop_assert_eq!(&answer.results, &expected_results);
        prop_assert_eq!(&answer.unanswered_peers, &expected_unanswered);
        let expected_completeness = if expected_unanswered.is_empty() {
            Completeness::Complete
        } else {
            Completeness::Partial
        };
        prop_assert_eq!(answer.completeness, Some(expected_completeness));
        prop_assert_eq!(answer.provenance.len(), 1 + expected_remote_hops);

        // Hop 0 is always the local store; remote hop indices are 1..=N.
        prop_assert_eq!(answer.provenance[0].hop_index, 0);
        prop_assert_eq!(&answer.provenance[0].peer_id, "origin");
        prop_assert_eq!(answer.provenance[0].generated_at, local_at);
        for (i, entry) in answer.provenance.iter().enumerate() {
            prop_assert_eq!(entry.hop_index, u32::try_from(i).unwrap());
        }

        // Full JSON round-trip preserves equality.
        let json = serde_json::to_vec(&answer).unwrap();
        let decoded: FanoutAnswer<u32> = serde_json::from_slice(&json).unwrap();
        prop_assert_eq!(decoded, answer);
    }
}
