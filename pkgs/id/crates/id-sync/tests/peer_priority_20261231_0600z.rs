//! Contract tests for `id_sync::federation::slices::b15_peer_priority` (#10229).

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, RemoteEntry, RoutingAdvice, Search, SearchError, SkipReason, Source, StopReason,
    plan,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b31_peer_classes::{PeerClass, PeerPolicy};

fn policy(
    peer_id: &str,
    class: PeerClass,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    PeerPolicy {
        peer_id: String::from(peer_id),
        class,
        operations: BTreeSet::new(),
        relay_granted: false,
        scope: String::from("default"),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

#[test]
fn plan_orders_by_priority_filters_ineligible_and_applies_routing_advice() {
    let req = RequestId([5u8; 32]);
    let remotes = vec![
        RemoteEntry {
            peer_id: String::from("p-second"),
            priority: 10,
        },
        RemoteEntry {
            peer_id: String::from("p-first"),
            priority: 5,
        },
        RemoteEntry {
            peer_id: String::from("p-tie"),
            priority: 10,
        },
        RemoteEntry {
            peer_id: String::from("p-first"),
            priority: 1,
        },
        RemoteEntry {
            peer_id: String::from("p-no-policy"),
            priority: 1,
        },
        RemoteEntry {
            peer_id: String::from("p-expired"),
            priority: 1,
        },
        RemoteEntry {
            peer_id: String::from("p-send-only"),
            priority: 1,
        },
        RemoteEntry {
            peer_id: String::from("p-disabled"),
            priority: 1,
        },
    ];

    let mut policies = BTreeMap::new();
    policies.insert(
        String::from("p-first"),
        policy("p-first", PeerClass::FullyTrusted, Some(0), Some(1_000)),
    );
    policies.insert(
        String::from("p-second"),
        policy(
            "p-second",
            PeerClass::AcceptSignedFrom,
            Some(0),
            Some(1_000),
        ),
    );
    policies.insert(
        String::from("p-tie"),
        policy("p-tie", PeerClass::FullyTrusted, Some(0), Some(1_000)),
    );
    policies.insert(
        String::from("p-expired"),
        policy("p-expired", PeerClass::FullyTrusted, Some(0), Some(50)),
    );
    policies.insert(
        String::from("p-send-only"),
        policy("p-send-only", PeerClass::SendOnly, Some(0), Some(1_000)),
    );
    policies.insert(
        String::from("p-disabled"),
        policy("p-disabled", PeerClass::FullyTrusted, Some(0), Some(1_000)),
    );

    let mut disabled = BTreeSet::new();
    disabled.insert(String::from("p-disabled"));

    let p = plan(req, &remotes, &policies, &disabled, None, 100);
    assert_eq!(p.order, vec!["p-first", "p-second", "p-tie"]);
    assert_eq!(p.eligible_count(), 3);
    assert_eq!(p.skipped_count(), 5);
    assert_eq!(
        p.skipped,
        vec![
            (String::from("p-first"), SkipReason::DuplicateEntry),
            (String::from("p-no-policy"), SkipReason::NoPolicy),
            (String::from("p-expired"), SkipReason::PolicyNotInForce),
            (String::from("p-send-only"), SkipReason::ClassForbidsQuery),
            (String::from("p-disabled"), SkipReason::Disabled),
        ]
    );

    // Advisory down status demotes p-first after healthy peers without dropping it.
    let mut advice = RoutingAdvice::default();
    advice.down.insert(String::from("p-first"));
    let reordered = plan(req, &remotes, &policies, &disabled, Some(&advice), 100);
    assert_eq!(reordered.order, vec!["p-second", "p-tie", "p-first"]);
}

#[test]
fn search_enforces_local_first_dedup_limit_and_deadline_gaps() -> Result<(), SearchError> {
    let req = RequestId([6u8; 32]);
    let remotes = vec![
        RemoteEntry {
            peer_id: String::from("r1"),
            priority: 1,
        },
        RemoteEntry {
            peer_id: String::from("r2"),
            priority: 2,
        },
        RemoteEntry {
            peer_id: String::from("r3"),
            priority: 3,
        },
    ];
    let mut policies = BTreeMap::new();
    for id in ["r1", "r2", "r3"] {
        policies.insert(
            String::from(id),
            policy(id, PeerClass::FullyTrusted, None, None),
        );
    }
    let p = plan(req, &remotes, &policies, &BTreeSet::new(), None, 10);

    let mut search = Search::new(p.clone(), 2, true, 100);
    assert_eq!(search.next(10), Err(SearchError::LocalNotFirst));

    let res_a = [0x11; 32];
    let res_b = [0x22; 32];
    search.record_local(Answer::Found(BTreeSet::from([res_a])))?;
    assert_eq!(
        search.record_local(Answer::NotFound),
        Err(SearchError::LocalAlreadyAnswered)
    );

    assert_eq!(search.next(15)?, Next::Ask(String::from("r1")));
    assert_eq!(
        search.record_remote("r2", Answer::NotFound),
        Err(SearchError::NotAsked)
    );
    // r1 returns duplicate res_a -> still only 1 distinct result, so search continues.
    search.record_remote("r1", Answer::Found(BTreeSet::from([res_a])))?;
    assert_eq!(search.result_count(), 1);

    assert_eq!(search.next(20)?, Next::Ask(String::from("r2")));
    search.record_remote("r2", Answer::Found(BTreeSet::from([res_b])))?;
    assert_eq!(search.result_count(), 2);

    // Limit reached stops before asking r3.
    assert_eq!(search.next(25)?, Next::Stop(StopReason::LimitReached));
    let out = search.outcome();
    assert!(out.is_stopped());
    assert!(out.has_gaps());
    assert_eq!(out.not_asked, vec![String::from("r3")]);
    assert_eq!(
        out.results.get(&res_a),
        Some(&BTreeSet::from([
            Source::Local,
            Source::Remote(String::from("r1"))
        ]))
    );

    // Deadline expiry while r1 is pending records r1 in failed_at.
    let mut timed = Search::new(p, 5, true, 50);
    timed.record_local(Answer::NotFound)?;
    assert_eq!(timed.next(10)?, Next::Ask(String::from("r1")));
    assert_eq!(timed.next(50)?, Next::Stop(StopReason::Deadline));
    let timed_out = timed.outcome();
    assert!(timed_out.local_not_found);
    assert_eq!(timed_out.failed_at, vec![String::from("r1")]);
    assert_eq!(
        timed_out.not_asked,
        vec![String::from("r2"), String::from("r3")]
    );

    Ok(())
}
