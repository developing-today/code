//! Property-based tests for [`id_sync::fanout_answer`] (Run 215 audit, Refs #11414).
//!
//! Covers:
//! - [`HopStatus`] mutually exclusive and exhaustive predicate partition
//!   (`is_answer`, `is_policy_exclusion`, `leaves_partial`) and serde `snake_case`
//!   round-trips;
//! - [`FanoutCollector`] local-only v1 JSON compatibility (`completeness: None`
//!   and omitted v2 keys);
//! - [`FanoutCollector`] deadline cutoff (`at >= deadline` coerced to
//!   [`HopStatus::Timeout`] with results/signatures dropped and `generated_at == deadline`),
//!   out-of-order recording preserving plan order, and progress counter conservation;
//! - [`FanoutCollector`] completeness and policy-exclusion semantics across
//!   `finish()` vs `finish_at_limit()`;
//! - [`FanoutError`] misuse paths (`DuplicatePeer`, `UnknownPeer`,
//!   `StatusNeedsResponse`, `AlreadyRecorded`);
//! - [`FanoutAnswer`] and [`ProvenanceEntry`] JSON round-trips plus
//!   `#[serde(deny_unknown_fields)]` rejection of injected outer and nested fields.

use std::collections::BTreeSet;

use id_sync::fanout_answer::{
    Completeness, FanoutAnswer, FanoutCollector, FanoutError, HopStatus, ProvenanceEntry,
};
use proptest::prelude::*;

const ALL_HOP_STATUSES: [HopStatus; 9] = [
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

fn hop_status_strategy() -> impl Strategy<Value = HopStatus> {
    prop::sample::select(&ALL_HOP_STATUSES[..])
}

fn non_answer_status_strategy() -> impl Strategy<Value = HopStatus> {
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

fn completeness_strategy() -> impl Strategy<Value = Completeness> {
    prop_oneof![Just(Completeness::Complete), Just(Completeness::Partial)]
}

#[derive(Clone, Debug)]
enum RemotePlanAction {
    Answer {
        results: Vec<String>,
        signature: String,
        receipt: Option<String>,
        at: u64,
    },
    Status {
        status: HopStatus,
        at: u64,
    },
    Unrecorded,
}

fn remote_action_strategy(deadline: u64) -> impl Strategy<Value = RemotePlanAction> {
    let at_strategy = prop_oneof![
        0u64..=deadline.saturating_add(500),
        Just(deadline.saturating_sub(1)),
        Just(deadline),
        Just(deadline.saturating_add(1)),
    ];
    prop_oneof![
        (
            prop::collection::vec("[a-z0-9]{1,6}", 0..=4),
            "[a-z0-9_-]{1,10}",
            prop::option::of("[a-z0-9_-]{1,10}"),
            at_strategy.clone(),
        )
            .prop_map(|(results, signature, receipt, at)| {
                RemotePlanAction::Answer {
                    results,
                    signature,
                    receipt,
                    at,
                }
            }),
        (non_answer_status_strategy(), at_strategy)
            .prop_map(|(status, at)| RemotePlanAction::Status { status, at }),
        Just(RemotePlanAction::Unrecorded),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// Every `HopStatus` falls into exactly one of `is_answer`,
    /// `is_policy_exclusion`, or `leaves_partial`, and round-trips through JSON.
    #[test]
    fn hop_status_partition_and_serde_round_trip(status in hop_status_strategy()) {
        let flags = [
            status.is_answer(),
            status.is_policy_exclusion(),
            status.leaves_partial(),
        ];
        let active_count = flags.iter().filter(|flag| **flag).count();
        prop_assert_eq!(active_count, 1);

        let Ok(json) = serde_json::to_string(&status) else {
            return Err(TestCaseError::fail("HopStatus failed to serialize"));
        };
        let Ok(round) = serde_json::from_str::<HopStatus>(&json) else {
            return Err(TestCaseError::fail("HopStatus failed to deserialize"));
        };
        prop_assert_eq!(round, status);
    }

    /// `Completeness` round-trips through JSON and rejects unknown variants.
    #[test]
    fn completeness_serde_round_trip_and_unknown_rejection(
        completeness in completeness_strategy(),
        bogus in "[a-z_]{1,16}".prop_filter("not a valid variant", |s| s != "complete" && s != "partial"),
    ) {
        let Ok(json) = serde_json::to_string(&completeness) else {
            return Err(TestCaseError::fail("Completeness failed to serialize"));
        };
        let Ok(round) = serde_json::from_str::<Completeness>(&json) else {
            return Err(TestCaseError::fail("Completeness failed to deserialize"));
        };
        prop_assert_eq!(round, completeness);

        let Ok(bogus_json) = serde_json::to_string(&bogus) else {
            return Err(TestCaseError::fail("bogus string failed to serialize"));
        };
        prop_assert!(serde_json::from_str::<Completeness>(&bogus_json).is_err());
    }

    /// A collector with zero planned remotes always produces a v1 local-only
    /// answer whose JSON contains only the `results` field.
    #[test]
    fn local_only_answer_preserves_v1_wire_shape(
        local_peer in "[a-z0-9_-]{1,12}",
        local_results in prop::collection::vec("[a-z0-9]{1,8}", 0..=8),
        local_at in any::<u64>(),
        deadline in any::<u64>(),
        stop_at_limit in any::<bool>(),
    ) {
        let collector = FanoutCollector::new(local_peer, local_results.clone(), local_at, deadline);
        prop_assert_eq!(collector.deadline(), deadline);
        prop_assert_eq!(collector.planned_count(), 0);
        prop_assert_eq!(collector.recorded_count(), 0);
        prop_assert_eq!(collector.pending_count(), 0);

        let answer = if stop_at_limit {
            collector.finish_at_limit()
        } else {
            collector.finish()
        };
        prop_assert!(answer.is_local_only());
        prop_assert!(!answer.is_complete());
        prop_assert!(!answer.is_partial());
        prop_assert_eq!(answer.unanswered_count(), 0);
        prop_assert!(answer.provenance.is_empty());
        prop_assert!(answer.unanswered_peers.is_empty());
        prop_assert_eq!(&answer.results, &local_results);

        let Ok(val) = serde_json::to_value(&answer) else {
            return Err(TestCaseError::fail("local-only FanoutAnswer failed to serialize"));
        };
        let Some(obj) = val.as_object() else {
            return Err(TestCaseError::fail("serialized FanoutAnswer was not a JSON object"));
        };
        prop_assert_eq!(obj.len(), 1);
        prop_assert!(obj.contains_key("results"));

        let Ok(round) = serde_json::from_value::<FanoutAnswer<String>>(val) else {
            return Err(TestCaseError::fail("local-only FanoutAnswer failed to deserialize"));
        };
        prop_assert_eq!(round, answer);
    }

    /// Arbitrary planned remote outcomes recorded in reverse order preserve plan
    /// order, enforce the strict `at < deadline` cutoff, conserve progress counts,
    /// and compute `Completeness` and `unanswered_peers` exactly.
    #[test]
    fn collector_deadline_order_and_completeness_invariants(
        local_results in prop::collection::vec("[a-z0-9]{1,6}", 0..=4),
        local_at in 0u64..1000,
        deadline in 1u64..10_000,
        actions in prop::collection::vec(remote_action_strategy(5_000), 1..=10),
        stop_at_limit in any::<bool>(),
    ) {
        let mut collector = FanoutCollector::new(
            "origin".to_owned(),
            local_results.clone(),
            local_at,
            deadline,
        );
        let peer_ids: Vec<String> = (0..actions.len()).map(|i| format!("peer-{i:02}")).collect();
        for peer in &peer_ids {
            let plan_res = collector.plan(peer, vec!["origin".to_owned(), peer.clone()]);
            prop_assert!(plan_res.is_ok());
        }
        prop_assert_eq!(collector.planned_count(), actions.len());

        // Record in reverse order to verify output always follows plan order.
        let mut expected_recorded = 0usize;
        for (peer, action) in peer_ids.iter().zip(actions.iter()).rev() {
            match action {
                RemotePlanAction::Answer {
                    results,
                    signature,
                    receipt,
                    at,
                } => {
                    let res = collector.record_answer(
                        peer,
                        results.clone(),
                        signature.clone(),
                        receipt.clone(),
                        *at,
                    );
                    prop_assert!(res.is_ok());
                    expected_recorded += 1;
                }
                RemotePlanAction::Status { status, at } => {
                    let res = collector.record_status(peer, *status, *at);
                    prop_assert!(res.is_ok());
                    expected_recorded += 1;
                }
                RemotePlanAction::Unrecorded => {}
            }
            prop_assert_eq!(collector.recorded_count(), expected_recorded);
            prop_assert_eq!(
                collector.recorded_count() + collector.pending_count(),
                collector.planned_count()
            );
        }

        let answer = if stop_at_limit {
            collector.finish_at_limit()
        } else {
            collector.finish()
        };

        prop_assert!(!answer.is_local_only());
        prop_assert_eq!(answer.unanswered_count(), answer.unanswered_peers.len());

        // Compute reference expectations in plan order.
        let mut expected_results = local_results.clone();
        let mut expected_unanswered = Vec::new();
        let mut expected_provenance = vec![ProvenanceEntry {
            hop_index: 0,
            peer_id: "origin".to_owned(),
            path: Vec::new(),
            status: if local_results.is_empty() {
                HopStatus::Empty
            } else {
                HopStatus::Answered
            },
            responder_signature: None,
            receipt_digest: None,
            generated_at: local_at,
        }];

        let mut hop_index = 0u32;
        for (peer, action) in peer_ids.iter().zip(actions.iter()) {
            let (status, kept_results, sig, rcpt, at) = match action {
                RemotePlanAction::Answer {
                    results,
                    signature,
                    receipt,
                    at,
                } => {
                    if *at >= deadline {
                        (HopStatus::Timeout, Vec::new(), None, None, deadline)
                    } else {
                        let st = if results.is_empty() {
                            HopStatus::Empty
                        } else {
                            HopStatus::Answered
                        };
                        (st, results.clone(), Some(signature.clone()), receipt.clone(), *at)
                    }
                }
                RemotePlanAction::Status { status, at } => (*status, Vec::new(), None, None, *at),
                RemotePlanAction::Unrecorded if stop_at_limit => continue,
                RemotePlanAction::Unrecorded => {
                    (HopStatus::Timeout, Vec::new(), None, None, deadline)
                }
            };
            hop_index = hop_index.saturating_add(1);
            if status.leaves_partial() {
                expected_unanswered.push(peer.clone());
            }
            expected_results.extend(kept_results);
            expected_provenance.push(ProvenanceEntry {
                hop_index,
                peer_id: peer.clone(),
                path: vec!["origin".to_owned(), peer.clone()],
                status,
                responder_signature: sig,
                receipt_digest: rcpt,
                generated_at: at,
            });
        }

        let expected_completeness = if expected_unanswered.is_empty() {
            Completeness::Complete
        } else {
            Completeness::Partial
        };

        prop_assert_eq!(answer.completeness, Some(expected_completeness));
        prop_assert_eq!(answer.is_complete(), expected_completeness == Completeness::Complete);
        prop_assert_eq!(answer.is_partial(), expected_completeness == Completeness::Partial);
        prop_assert_eq!(&answer.results, &expected_results);
        prop_assert_eq!(&answer.unanswered_peers, &expected_unanswered);
        prop_assert_eq!(&answer.provenance, &expected_provenance);

        // Verify JSON round-trip and deny_unknown_fields on both outer and nested levels.
        let Ok(mut val) = serde_json::to_value(&answer) else {
            return Err(TestCaseError::fail("FanoutAnswer failed to serialize"));
        };
        let Ok(round) = serde_json::from_value::<FanoutAnswer<String>>(val.clone()) else {
            return Err(TestCaseError::fail("FanoutAnswer failed to deserialize"));
        };
        prop_assert_eq!(round, answer);

        let mut outer_tampered = val.clone();
        if let Some(obj) = outer_tampered.as_object_mut() {
            obj.insert("unexpected_outer_field".to_owned(), serde_json::json!(1));
        }
        prop_assert!(serde_json::from_value::<FanoutAnswer<String>>(outer_tampered).is_err());

        if let Some(first) = val
            .get_mut("provenance")
            .and_then(|p| p.as_array_mut())
            .and_then(|arr| arr.first_mut())
            .and_then(|entry| entry.as_object_mut())
        {
            first.insert("unexpected_hop_field".to_owned(), serde_json::json!(true));
            prop_assert!(serde_json::from_value::<FanoutAnswer<String>>(val).is_err());
        }
    }

    /// Collector error paths refuse duplicate planning, unknown peers,
    /// answer statuses passed to `record_status`, and double recording without
    /// mutating previously recorded state.
    #[test]
    fn collector_misuse_errors_are_enforced(
        peers in prop::collection::btree_set("[a-z0-9]{1,8}", 1..=6),
        unknown in "unknown-[a-z0-9]{1,6}",
        answer_status in prop_oneof![Just(HopStatus::Answered), Just(HopStatus::Empty)],
        non_answer_status in non_answer_status_strategy(),
    ) {
        let peer_list: Vec<String> = peers.into_iter().collect();
        let mut collector = FanoutCollector::<String>::new("origin".to_owned(), Vec::new(), 0, 1000);
        for peer in &peer_list {
            prop_assert!(collector.plan(peer, vec!["origin".to_owned(), peer.clone()]).is_ok());
            prop_assert_eq!(
                collector.plan(peer, Vec::new()),
                Err(FanoutError::DuplicatePeer(peer.clone()))
            );
        }

        let peer_set: BTreeSet<&str> = peer_list.iter().map(String::as_str).collect();
        if !peer_set.contains(unknown.as_str()) {
            prop_assert_eq!(
                collector.record_status(&unknown, non_answer_status, 10),
                Err(FanoutError::UnknownPeer(unknown.clone()))
            );
            prop_assert_eq!(
                collector.record_answer(&unknown, Vec::new(), "sig".to_owned(), None, 10),
                Err(FanoutError::UnknownPeer(unknown))
            );
        }

        let first = &peer_list[0];
        prop_assert_eq!(
            collector.record_status(first, answer_status, 10),
            Err(FanoutError::StatusNeedsResponse(answer_status))
        );
        prop_assert!(collector.record_status(first, non_answer_status, 25).is_ok());
        prop_assert_eq!(
            collector.record_status(first, HopStatus::Timeout, 50),
            Err(FanoutError::AlreadyRecorded(first.clone()))
        );
        prop_assert_eq!(
            collector.record_answer(first, vec!["x".to_owned()], "sig".to_owned(), None, 50),
            Err(FanoutError::AlreadyRecorded(first.clone()))
        );
    }
}
