#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_grants::{
    AccessRequest, Decision, Delegation, Duration, Grant, GrantError, GrantId, GrantSet,
    MAX_DELEGATION_DEPTH, Operation, Requester, Scope, Subject,
};

fn make_read_grant(id: &str, duration: Duration) -> Grant {
    Grant {
        id: GrantId(id.to_owned()),
        issuer: "owner-1".to_owned(),
        subject: Subject::Identity("alice".to_owned()),
        scopes: BTreeSet::from([Scope::Object("doc-1".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration,
        delegation: Delegation::default(),
        parent: None,
    }
}

#[test]
fn grant_set_authorizes_revokes_and_consumes_snapshot_once() {
    assert_eq!(MAX_DELEGATION_DEPTH, 64);
    assert_eq!(Operation::Read.name(), "read");

    let mut set = GrantSet::new();
    let g_id = GrantId("g-1".to_owned());
    set.insert_root(make_read_grant("g-1", Duration::ExpiresAt(500)))
        .unwrap();

    let alice = Requester {
        identity: "alice".to_owned(),
        groups: BTreeSet::new(),
    };
    let req_ok = AccessRequest {
        requester: Some(&alice),
        object: "doc-1",
        collection: None,
        operation: Operation::Read,
        now: 500,
    };
    assert_eq!(set.authorize(&req_ok), Decision::Allow(g_id.clone()));

    let req_expired = AccessRequest { now: 501, ..req_ok };
    assert_eq!(set.authorize(&req_expired), Decision::Deny);

    assert!(set.revoke(&g_id));
    assert!(!set.is_live(&g_id, 400));
    assert_eq!(set.authorize(&req_ok), Decision::Deny);

    let snap_id = GrantId("g-snap".to_owned());
    set.insert_root(make_read_grant("g-snap", Duration::SnapshotOnce))
        .unwrap();
    assert!(set.is_live(&snap_id, 100));
    assert_eq!(set.authorize(&req_ok), Decision::Allow(snap_id.clone()));
    assert!(set.consume_snapshot(&snap_id));
    // Consumption is not liveness: is_live answers lineage/expiry only
    // (id-grants lib.rs is_live doc); the served snapshot stops
    // authorizing and stops counting as live-consumable.
    assert!(set.is_live(&snap_id, 100));
    assert_eq!(set.consumed_count(), 1);
    assert_eq!(set.authorize(&req_ok), Decision::Deny);
}

#[test]
fn grant_validate_rejects_subscribe_without_read() {
    let mut g = make_read_grant("g-bad", Duration::Standing);
    g.operations = BTreeSet::from([Operation::Subscribe]);
    assert_eq!(g.validate(), Err(GrantError::SubscribeWithoutRead));
}
