//! Integration tests for `id_sync::federation::slices::b15_peer_priority`
//! (`plan`, `RoutingAdvice`, and `Search`, Refs #10229).

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, RemoteEntry, ResultId, RoutingAdvice, Search, SearchError, SkipReason, Source,
    StopReason, plan,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b31_peer_classes::{PeerClass, PeerPolicy};

fn req_id(byte: u8) -> RequestId {
    RequestId([byte; 32])
}

fn res(byte: u8) -> ResultId {
    [byte; 32]
}

fn policy(
    peer_id: &str,
    class: PeerClass,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    PeerPolicy {
        peer_id: peer_id.to_owned(),
        class,
        operations: BTreeSet::new(),
        relay_granted: false,
        scope: "default".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

fn entry(peer_id: &str, priority: u32) -> RemoteEntry {
    RemoteEntry {
        peer_id: peer_id.to_owned(),
        priority,
    }
}

#[test]
fn plan_filters_all_skip_reasons_orders_deterministically_and_applies_routing_advice() {
    assert_eq!(SkipReason::NoPolicy.as_str(), "no_policy");
    assert_eq!(SkipReason::PolicyNotInForce.as_str(), "policy_not_in_force");
    assert_eq!(
        SkipReason::ClassForbidsQuery.as_str(),
        "class_forbids_query"
    );
    assert_eq!(SkipReason::Disabled.as_str(), "disabled");
    assert_eq!(SkipReason::DuplicateEntry.as_str(), "duplicate_entry");

    let mut policies = BTreeMap::new();
    policies.insert(
        "p-high-b".to_owned(),
        policy("p-high-b", PeerClass::FullyTrusted, Some(100), Some(500)),
    );
    policies.insert(
        "p-high-a".to_owned(),
        policy(
            "p-high-a",
            PeerClass::AcceptSignedFrom,
            Some(100),
            Some(500),
        ),
    );
    policies.insert(
        "p-top".to_owned(),
        policy("p-top", PeerClass::FullyTrusted, None, None),
    );
    policies.insert(
        "p-future".to_owned(),
        policy("p-future", PeerClass::FullyTrusted, Some(201), None),
    );
    policies.insert(
        "p-expired".to_owned(),
        policy("p-expired", PeerClass::FullyTrusted, Some(50), Some(200)),
    );
    policies.insert(
        "p-send-only".to_owned(),
        policy("p-send-only", PeerClass::SendOnly, None, None),
    );
    policies.insert(
        "p-unknown".to_owned(),
        policy("p-unknown", PeerClass::Unknown, None, None),
    );
    policies.insert(
        "p-disabled".to_owned(),
        policy("p-disabled", PeerClass::FullyTrusted, None, None),
    );

    let disabled: BTreeSet<String> = ["p-disabled".to_owned()].into_iter().collect();
    let remotes = vec![
        entry("p-high-b", 10),
        entry("p-no-policy", 1),
        entry("p-future", 1),
        entry("p-expired", 1),
        entry("p-send-only", 1),
        entry("p-unknown", 1),
        entry("p-disabled", 1),
        entry("p-high-a", 10),
        entry("p-high-b", 0), // duplicate at lower priority is still skipped
        entry("p-top", 2),
    ];

    let without_advice = plan(req_id(1), &remotes, &policies, &disabled, None, 200);
    assert_eq!(without_advice.request_id, req_id(1));
    assert_eq!(without_advice.eligible_count(), 3);
    assert_eq!(without_advice.skipped_count(), 7);
    assert!(!without_advice.is_empty());
    // Ascending priority, tie-broken by list position (p-high-b before p-high-a).
    assert_eq!(
        without_advice.order,
        vec![
            "p-top".to_owned(),
            "p-high-b".to_owned(),
            "p-high-a".to_owned()
        ]
    );
    assert_eq!(
        without_advice.skipped,
        vec![
            ("p-no-policy".to_owned(), SkipReason::NoPolicy),
            ("p-future".to_owned(), SkipReason::PolicyNotInForce),
            ("p-expired".to_owned(), SkipReason::PolicyNotInForce),
            ("p-send-only".to_owned(), SkipReason::ClassForbidsQuery),
            ("p-unknown".to_owned(), SkipReason::ClassForbidsQuery),
            ("p-disabled".to_owned(), SkipReason::Disabled),
            ("p-high-b".to_owned(), SkipReason::DuplicateEntry),
        ]
    );

    // RoutingAdvice demotes down peers after healthy peers, never removes them,
    // and never makes ineligible peers eligible.
    let advice = RoutingAdvice {
        down: ["p-top".to_owned(), "p-disabled".to_owned()]
            .into_iter()
            .collect(),
    };
    let with_advice = plan(
        req_id(1),
        &remotes,
        &policies,
        &disabled,
        Some(&advice),
        200,
    );
    assert_eq!(
        with_advice.order,
        vec![
            "p-high-b".to_owned(),
            "p-high-a".to_owned(),
            "p-top".to_owned()
        ]
    );
    assert_eq!(with_advice.skipped, without_advice.skipped);
}

#[test]
fn search_enforces_local_first_dedup_limit_and_per_peer_absence_semantics() {
    assert_eq!(StopReason::LimitReached.as_str(), "limit_reached");
    assert_eq!(StopReason::Exhausted.as_str(), "exhausted");
    assert_eq!(StopReason::Deadline.as_str(), "deadline");

    let mut policies = BTreeMap::new();
    for peer in ["p1", "p2", "p3"] {
        policies.insert(
            peer.to_owned(),
            policy(peer, PeerClass::FullyTrusted, None, None),
        );
    }
    let remotes = vec![entry("p1", 1), entry("p2", 2), entry("p3", 3)];
    let p = plan(req_id(2), &remotes, &policies, &BTreeSet::new(), None, 100);
    let mut search = Search::new(p, 2, true, 500);

    // Consulting remotes before local store answers is refused.
    assert_eq!(search.next(100), Err(SearchError::LocalNotFirst));
    assert_eq!(
        search.record_remote("p1", Answer::NotFound),
        Err(SearchError::NotAsked)
    );

    // Local store returns 1 result; second record_local is refused.
    let r1 = res(1);
    let r2 = res(2);
    assert_eq!(
        search.record_local(Answer::Found([r1].into_iter().collect())),
        Ok(())
    );
    assert_eq!(
        search.record_local(Answer::NotFound),
        Err(SearchError::LocalAlreadyAnswered)
    );
    assert_eq!(search.result_count(), 1);
    assert_eq!(search.remaining_remotes(), 3);

    // Ask p1; calling next again before p1 answers repeats Ask("p1").
    assert_eq!(search.next(110), Ok(Next::Ask("p1".to_owned())));
    assert_eq!(search.next(120), Ok(Next::Ask("p1".to_owned())));
    assert_eq!(
        search.record_remote("p2", Answer::NotFound),
        Err(SearchError::NotAsked)
    );

    // p1 returns duplicate r1: deduplicated count stays 1, so search continues to p2.
    assert_eq!(
        search.record_remote("p1", Answer::Found([r1].into_iter().collect())),
        Ok(())
    );
    assert_eq!(search.result_count(), 1);
    assert_eq!(search.next(130), Ok(Next::Ask("p2".to_owned())));

    // p2 returns r2: deduplicated count hits limit=2 -> LimitReached, p3 never asked.
    assert_eq!(
        search.record_remote("p2", Answer::Found([r2].into_iter().collect())),
        Ok(())
    );
    assert_eq!(search.next(140), Ok(Next::Stop(StopReason::LimitReached)));
    assert!(search.is_stopped());

    let out = search.outcome();
    assert_eq!(out.result_count(), 2);
    assert!(out.is_stopped());
    assert!(out.has_gaps()); // p3 was not asked
    assert!(!out.local_not_found);
    assert_eq!(out.not_asked, vec!["p3".to_owned()]);
    assert_eq!(
        out.results.get(&r1),
        Some(
            &[Source::Local, Source::Remote("p1".to_owned())]
                .into_iter()
                .collect()
        )
    );
    assert_eq!(
        out.results.get(&r2),
        Some(&[Source::Remote("p2".to_owned())].into_iter().collect())
    );
}

#[test]
fn search_records_deadline_failure_for_in_flight_peer_and_exhaustion_without_gaps() {
    let mut policies = BTreeMap::new();
    for peer in ["p1", "p2"] {
        policies.insert(
            peer.to_owned(),
            policy(peer, PeerClass::AcceptSignedFrom, None, None),
        );
    }
    let remotes = vec![entry("p1", 1), entry("p2", 2)];

    // Case 1: deadline passes while p1 is in flight -> p1 recorded in failed_at, p2 in not_asked.
    let p_dl = plan(req_id(3), &remotes, &policies, &BTreeSet::new(), None, 100);
    let mut s_dl = Search::new(p_dl, 5, true, 200);
    assert_eq!(s_dl.record_local(Answer::NotFound), Ok(()));
    assert_eq!(s_dl.next(150), Ok(Next::Ask("p1".to_owned())));
    assert_eq!(s_dl.next(200), Ok(Next::Stop(StopReason::Deadline)));
    let out_dl = s_dl.outcome();
    assert!(out_dl.local_not_found);
    assert_eq!(out_dl.failed_at, vec!["p1".to_owned()]);
    assert_eq!(out_dl.not_asked, vec!["p2".to_owned()]);
    assert_eq!(out_dl.pending, None);
    assert!(out_dl.has_gaps());

    // Case 2: all peers answer NotFound -> Exhausted with absent_at populated and has_gaps == false.
    let p_ex = plan(req_id(4), &remotes, &policies, &BTreeSet::new(), None, 100);
    let mut s_ex = Search::new(p_ex, 5, true, 500);
    assert_eq!(s_ex.record_local(Answer::NotFound), Ok(()));
    assert_eq!(s_ex.next(110), Ok(Next::Ask("p1".to_owned())));
    assert_eq!(s_ex.record_remote("p1", Answer::NotFound), Ok(()));
    assert_eq!(s_ex.next(120), Ok(Next::Ask("p2".to_owned())));
    assert_eq!(s_ex.record_remote("p2", Answer::NotFound), Ok(()));
    assert_eq!(s_ex.next(130), Ok(Next::Stop(StopReason::Exhausted)));
    let out_ex = s_ex.outcome();
    assert!(out_ex.local_not_found);
    assert_eq!(out_ex.absent_at, vec!["p1".to_owned(), "p2".to_owned()]);
    assert!(out_ex.failed_at.is_empty());
    assert!(out_ex.not_asked.is_empty());
    assert!(!out_ex.has_gaps());
}
