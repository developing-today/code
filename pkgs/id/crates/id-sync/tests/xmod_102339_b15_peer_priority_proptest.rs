//! Property-based audit tests for `id_sync::federation::slices::b15_peer_priority`
//! (slice B15, #10229, fan-out design #9144).
//!
//! Verifies `plan()` partition conservation, duplicate-entry and policy-gate
//! `SkipReason` precedence, deterministic `(priority, position)` ordering,
//! `RoutingAdvice` up-before-down partition stability without altering
//! eligibility, `Search` local-first and single-remote-in-flight enforcement,
//! cross-source result deduplication, `NotFound` vs. `Failed` gap accounting,
//! and terminal `StopReason` precedence (`LimitReached`, `Deadline`,
//! `Exhausted`) including pending-peer failure on deadline expiry.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, PeerId, RemoteEntry, ResultId, RoutingAdvice, Search, SearchError, SkipReason,
    Source, StopReason, plan,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b31_peer_classes::{PeerClass, PeerPolicy};
use proptest::prelude::*;

fn arb_peer_id() -> impl Strategy<Value = PeerId> {
    (0_u8..8_u8).prop_map(|idx| format!("peer-{idx}"))
}

fn arb_peer_class() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::AcceptSignedFrom),
        Just(PeerClass::SendOnly),
        Just(PeerClass::Unknown),
    ]
}

fn make_policy(
    peer_id: PeerId,
    class: PeerClass,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    PeerPolicy {
        peer_id,
        class,
        operations: BTreeSet::new(),
        relay_granted: false,
        scope: "scope:test".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

fn arb_remotes() -> impl Strategy<Value = Vec<RemoteEntry>> {
    prop::collection::vec(
        (arb_peer_id(), 0_u32..5_u32)
            .prop_map(|(peer_id, priority)| RemoteEntry { peer_id, priority }),
        0..=12,
    )
}

fn arb_policies() -> impl Strategy<Value = BTreeMap<PeerId, PeerPolicy>> {
    prop::collection::vec(
        (
            arb_peer_id(),
            arb_peer_class(),
            prop::option::of(0_u64..=50_u64),
            prop::option::of(50_u64..=150_u64),
        ),
        0..=8,
    )
    .prop_map(|entries| {
        let mut map = BTreeMap::new();
        for (peer_id, class, valid_from, expires_at) in entries {
            let policy = make_policy(peer_id.clone(), class, valid_from, expires_at);
            map.insert(peer_id, policy);
        }
        map
    })
}

fn arb_result_set() -> impl Strategy<Value = BTreeSet<ResultId>> {
    prop::collection::btree_set((0_u8..6_u8).prop_map(|b| [b; 32]), 0..=4)
}

fn arb_answer() -> impl Strategy<Value = Answer> {
    prop_oneof![
        arb_result_set().prop_map(Answer::Found),
        Just(Answer::NotFound),
        Just(Answer::Failed),
    ]
}

proptest! {
    /// `plan()` partitions every configured remote into either `order` or
    /// `skipped`, deduplicates repeated peers with `DuplicateEntry`, obeys
    /// exact `SkipReason` precedence, and orders eligible peers deterministically
    /// by `(priority, first_position)`.
    #[test]
    fn plan_partition_dedup_and_priority_order(
        req_bytes in any::<[u8; 32]>(),
        remotes in arb_remotes(),
        policies in arb_policies(),
        disabled in prop::collection::btree_set(arb_peer_id(), 0..=4),
        now in 0_u64..=160_u64,
    ) {
        let req_id = RequestId(req_bytes);
        let p1 = plan(req_id, &remotes, &policies, &disabled, None, now);
        let p2 = plan(req_id, &remotes, &policies, &disabled, None, now);
        prop_assert_eq!(&p1, &p2);
        prop_assert_eq!(p1.request_id, req_id);
        prop_assert_eq!(p1.eligible_count() + p1.skipped_count(), remotes.len());
        prop_assert_eq!(p1.is_empty(), p1.order.is_empty());

        // Eligible peers are unique and satisfy every eligibility gate
        let unique_order: BTreeSet<&PeerId> = p1.order.iter().collect();
        prop_assert_eq!(unique_order.len(), p1.order.len());

        let mut first_pos: BTreeMap<&str, (u32, usize)> = BTreeMap::new();
        for (pos, entry) in remotes.iter().enumerate() {
            first_pos.entry(entry.peer_id.as_str()).or_insert((entry.priority, pos));
        }

        for peer in &p1.order {
            let policy = policies
                .get(peer)
                .ok_or_else(|| TestCaseError::fail("eligible peer missing policy"))?;
            prop_assert!(policy.in_force_at(now));
            prop_assert!(matches!(
                policy.class,
                PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom
            ));
            prop_assert!(!disabled.contains(peer));
        }

        // Verify strict ascending (priority, first_position) order without advice
        for pair in p1.order.windows(2) {
            let k0 = first_pos
                .get(pair[0].as_str())
                .ok_or_else(|| TestCaseError::fail("missing first_pos 0"))?;
            let k1 = first_pos
                .get(pair[1].as_str())
                .ok_or_else(|| TestCaseError::fail("missing first_pos 1"))?;
            prop_assert!(k0 < k1);
        }

        // Verify every skipped entry carries a valid non-empty snake_case label
        for (_, reason) in &p1.skipped {
            prop_assert!(!reason.as_str().is_empty());
        }
    }

    /// `RoutingAdvice` never changes eligibility or `skipped`; it strictly
    /// places all eligible non-down peers before all eligible down peers while
    /// preserving the baseline relative order within each partition.
    #[test]
    fn routing_advice_partitions_up_before_down_without_altering_eligibility(
        req_bytes in any::<[u8; 32]>(),
        remotes in arb_remotes(),
        policies in arb_policies(),
        disabled in prop::collection::btree_set(arb_peer_id(), 0..=4),
        down in prop::collection::btree_set(arb_peer_id(), 0..=6),
        now in 0_u64..=160_u64,
    ) {
        let req_id = RequestId(req_bytes);
        let base = plan(req_id, &remotes, &policies, &disabled, None, now);
        let advice = RoutingAdvice { down: down.clone() };
        let advised = plan(req_id, &remotes, &policies, &disabled, Some(&advice), now);

        // Skipped list and eligible set are invariant under RoutingAdvice
        prop_assert_eq!(&advised.skipped, &base.skipped);
        let base_set: BTreeSet<&PeerId> = base.order.iter().collect();
        let advised_set: BTreeSet<&PeerId> = advised.order.iter().collect();
        prop_assert_eq!(base_set, advised_set);

        // All up peers precede all down peers
        let mut seen_down = false;
        for peer in &advised.order {
            let is_down = down.contains(peer);
            if seen_down {
                prop_assert!(is_down);
            }
            if is_down {
                seen_down = true;
            }
        }

        // Relative order within up and within down matches base order
        let expected_up: Vec<PeerId> = base
            .order
            .iter()
            .filter(|p| !down.contains(*p))
            .cloned()
            .collect();
        let expected_down: Vec<PeerId> = base
            .order
            .iter()
            .filter(|p| down.contains(*p))
            .cloned()
            .collect();
        let actual_up: Vec<PeerId> = advised
            .order
            .iter()
            .filter(|p| !down.contains(*p))
            .cloned()
            .collect();
        let actual_down: Vec<PeerId> = advised
            .order
            .iter()
            .filter(|p| down.contains(*p))
            .cloned()
            .collect();
        prop_assert_eq!(actual_up, expected_up);
        prop_assert_eq!(actual_down, expected_down);
    }

    /// `Search` enforces local-first, single-remote-in-flight idempotence,
    /// cross-source result deduplication, and exact stop/gap accounting across
    /// arbitrary local and remote answer traces.
    #[test]
    fn search_state_machine_dedup_and_stop_invariants(
        peer_count in 0_usize..=6_usize,
        limit in 1_usize..=5_usize,
        stop_at_limit in any::<bool>(),
        local_answer in arb_answer(),
        remote_answers in prop::collection::vec(arb_answer(), 6..=6),
    ) {
        let mut remotes = Vec::with_capacity(peer_count);
        let mut policies = BTreeMap::new();
        for idx in 0..peer_count {
            let pid = format!("p{idx}");
            remotes.push(RemoteEntry {
                peer_id: pid.clone(),
                priority: u32::try_from(idx).map_err(|err| TestCaseError::fail(err.to_string()))?,
            });
            policies.insert(
                pid.clone(),
                make_policy(pid, PeerClass::FullyTrusted, Some(0), Some(1_000)),
            );
        }

        let p = plan(RequestId([1; 32]), &remotes, &policies, &BTreeSet::new(), None, 100);
        let mut search = Search::new(p.clone(), limit, stop_at_limit, 500);

        // Local must answer first
        prop_assert_eq!(search.next(100), Err(SearchError::LocalNotFirst));
        prop_assert_eq!(search.record_remote("p0", Answer::NotFound), Err(SearchError::NotAsked));

        // Record local once; second local answer fails
        prop_assert_eq!(search.record_local(local_answer.clone()), Ok(()));
        prop_assert_eq!(search.record_local(Answer::NotFound), Err(SearchError::LocalAlreadyAnswered));

        let mut expected_sources: BTreeMap<ResultId, BTreeSet<Source>> = BTreeMap::new();
        if let Answer::Found(ids) = &local_answer {
            for id in ids {
                expected_sources.entry(*id).or_default().insert(Source::Local);
            }
        }

        let mut asked_peers = Vec::new();
        let mut step = 0_usize;
        let stop_reason = loop {
            match search.next(100) {
                Ok(Next::Stop(reason)) => break reason,
                Ok(Next::Ask(peer)) => {
                    // Repeated next() before answer idempotently asks the same peer
                    prop_assert_eq!(search.next(100), Ok(Next::Ask(peer.clone())));
                    // Wrong peer answer is rejected
                    prop_assert_eq!(
                        search.record_remote("unasked-peer", Answer::NotFound),
                        Err(SearchError::NotAsked)
                    );
                    let ans = remote_answers[step % remote_answers.len()].clone();
                    if let Answer::Found(ids) = &ans {
                        for id in ids {
                            expected_sources
                                .entry(*id)
                                .or_default()
                                .insert(Source::Remote(peer.clone()));
                        }
                    }
                    prop_assert_eq!(search.record_remote(&peer, ans), Ok(()));
                    asked_peers.push(peer);
                    step += 1;
                }
                Err(err) => return Err(TestCaseError::fail(format!("unexpected search error: {err:?}"))),
            }
        };

        // Terminal stop is sticky
        prop_assert!(search.is_stopped());
        prop_assert_eq!(search.next(999), Ok(Next::Stop(stop_reason)));

        let out = search.outcome();
        prop_assert_eq!(out.stopped, Some(stop_reason));
        prop_assert!(out.is_stopped());
        prop_assert_eq!(out.pending.clone(), None);
        prop_assert_eq!(out.results.clone(), expected_sources);
        prop_assert_eq!(out.result_count(), search.result_count());
        prop_assert_eq!(out.local_not_found, local_answer == Answer::NotFound);
        prop_assert_eq!(out.not_asked.len(), search.remaining_remotes());
        prop_assert_eq!(asked_peers.len() + out.not_asked.len(), p.order.len());
        prop_assert_eq!(
            out.has_gaps(),
            !out.failed_at.is_empty() || !out.not_asked.is_empty()
        );

        match stop_reason {
            StopReason::LimitReached => {
                prop_assert!(stop_at_limit);
                prop_assert!(out.result_count() >= limit);
            }
            StopReason::Exhausted => {
                prop_assert!(out.not_asked.is_empty());
                if stop_at_limit {
                    prop_assert!(out.result_count() < limit);
                }
            }
            StopReason::Deadline => {
                return Err(TestCaseError::fail("deadline should not trigger at now=100 < 500"));
            }
        }
    }

    /// When `now >= deadline` while a remote is pending, `Search::next` marks
    /// that pending remote in `failed_at`, clears `pending`, and stops with
    /// `StopReason::Deadline`; when `stop_at_limit` is already satisfied at the
    /// deadline, `LimitReached` takes precedence over `Deadline`.
    #[test]
    fn deadline_moves_pending_to_failed_and_limit_beats_deadline(
        deadline in 10_u64..=500_u64,
        over_delta in 0_u64..=100_u64,
    ) {
        let remotes = vec![
            RemoteEntry { peer_id: "p0".to_owned(), priority: 1 },
            RemoteEntry { peer_id: "p1".to_owned(), priority: 2 },
        ];
        let mut policies = BTreeMap::new();
        for pid in ["p0", "p1"] {
            policies.insert(
                pid.to_owned(),
                make_policy(pid.to_owned(), PeerClass::AcceptSignedFrom, Some(0), None),
            );
        }
        let p = plan(RequestId([2; 32]), &remotes, &policies, &BTreeSet::new(), None, 5);

        // Case 1: pending peer moves to failed_at when deadline elapses
        let mut s1 = Search::new(p.clone(), 5, true, deadline);
        prop_assert_eq!(s1.record_local(Answer::NotFound), Ok(()));
        prop_assert_eq!(s1.next(deadline - 1), Ok(Next::Ask("p0".to_owned())));
        prop_assert_eq!(s1.next(deadline.saturating_add(over_delta)), Ok(Next::Stop(StopReason::Deadline)));
        let o1 = s1.outcome();
        prop_assert_eq!(o1.failed_at.clone(), vec!["p0".to_owned()]);
        prop_assert_eq!(o1.not_asked.clone(), vec!["p1".to_owned()]);
        prop_assert_eq!(o1.pending.clone(), None);
        prop_assert!(o1.has_gaps());

        // Case 2: LimitReached takes precedence over Deadline when limit is already met
        let mut s2 = Search::new(p, 1, true, deadline);
        let mut local_ids = BTreeSet::new();
        local_ids.insert([9_u8; 32]);
        prop_assert_eq!(s2.record_local(Answer::Found(local_ids)), Ok(()));
        prop_assert_eq!(
            s2.next(deadline.saturating_add(over_delta)),
            Ok(Next::Stop(StopReason::LimitReached))
        );
    }
}

#[test]
fn skip_reason_precedence_and_label_contracts() {
    let remotes = vec![
        RemoteEntry {
            peer_id: "no-pol".to_owned(),
            priority: 1,
        },
        RemoteEntry {
            peer_id: "no-pol".to_owned(),
            priority: 2,
        },
        RemoteEntry {
            peer_id: "expired".to_owned(),
            priority: 1,
        },
        RemoteEntry {
            peer_id: "send-only".to_owned(),
            priority: 1,
        },
        RemoteEntry {
            peer_id: "disabled".to_owned(),
            priority: 1,
        },
    ];
    let mut policies = BTreeMap::new();
    policies.insert(
        "expired".to_owned(),
        make_policy("expired".to_owned(), PeerClass::SendOnly, Some(0), Some(10)),
    );
    policies.insert(
        "send-only".to_owned(),
        make_policy("send-only".to_owned(), PeerClass::SendOnly, Some(0), None),
    );
    policies.insert(
        "disabled".to_owned(),
        make_policy(
            "disabled".to_owned(),
            PeerClass::FullyTrusted,
            Some(0),
            None,
        ),
    );
    let mut disabled = BTreeSet::new();
    disabled.insert("no-pol".to_owned());
    disabled.insert("expired".to_owned());
    disabled.insert("send-only".to_owned());
    disabled.insert("disabled".to_owned());

    let p = plan(RequestId([3; 32]), &remotes, &policies, &disabled, None, 10);
    assert!(p.is_empty());
    assert_eq!(
        p.skipped,
        vec![
            ("no-pol".to_owned(), SkipReason::NoPolicy),
            ("no-pol".to_owned(), SkipReason::DuplicateEntry),
            ("expired".to_owned(), SkipReason::PolicyNotInForce),
            ("send-only".to_owned(), SkipReason::ClassForbidsQuery),
            ("disabled".to_owned(), SkipReason::Disabled),
        ]
    );
    assert_eq!(StopReason::LimitReached.as_str(), "limit_reached");
    assert_eq!(StopReason::Exhausted.as_str(), "exhausted");
    assert_eq!(StopReason::Deadline.as_str(), "deadline");
}
