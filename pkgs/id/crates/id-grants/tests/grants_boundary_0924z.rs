#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Additive integration tests for `id_grants` authorization boundaries,
//! group-subject matching, revocation idempotence, and unlisted publication rules.

use std::collections::{BTreeMap, BTreeSet};

use id_grants::publication::{
    ClassLevel, DiscoveryMode, Publications, PublishRequest, ShareId, UNLISTED_LABEL,
};
use id_grants::{
    AccessRequest, Decision, Delegation, Duration, Grant, GrantError, GrantId, GrantSet, Operation,
    Requester, Scope, Subject,
};

fn grant_for(
    id: &str,
    subject: Subject,
    scopes: BTreeSet<Scope>,
    ops: BTreeSet<Operation>,
) -> Grant {
    Grant {
        id: GrantId(id.to_owned()),
        issuer: "owner-0924z".to_owned(),
        subject,
        scopes,
        operations: ops,
        duration: Duration::Standing,
        delegation: Delegation::default(),
        parent: None,
    }
}

#[test]
fn group_subject_authorizes_member_and_denies_non_member_or_anonymous() {
    let mut set = GrantSet::new();
    let gid = GrantId("g-group-read".to_owned());
    set.insert_root(grant_for(
        "g-group-read",
        Subject::Group("editors".to_owned()),
        BTreeSet::from([Scope::Object("doc-924".to_owned())]),
        BTreeSet::from([Operation::Read]),
    ))
    .unwrap();

    let member = Requester {
        identity: "bob".to_owned(),
        groups: BTreeSet::from(["editors".to_owned()]),
    };
    let outsider = Requester {
        identity: "eve".to_owned(),
        groups: BTreeSet::from(["viewers".to_owned()]),
    };

    let ok_req = AccessRequest {
        requester: Some(&member),
        object: "doc-924",
        collection: None,
        operation: Operation::Read,
        now: 100,
    };
    assert_eq!(set.authorize(&ok_req), Decision::Allow(gid.clone()));

    let outsider_req = AccessRequest {
        requester: Some(&outsider),
        ..ok_req
    };
    assert_eq!(set.authorize(&outsider_req), Decision::Deny);

    let anon_req = AccessRequest {
        requester: None,
        ..ok_req
    };
    assert_eq!(set.authorize(&anon_req), Decision::Deny);

    // Revocation is idempotent in effect. On current main revoke() returns
    // whether the grant is known (lib.rs docs), so a repeat revoke of a
    // known grant also returns true; the revoked set still holds it once
    // and authorization stays denied.
    assert!(set.revoke(&gid));
    assert!(set.revoke(&gid));
    assert_eq!(set.revoked_count(), 1);
    assert_eq!(set.authorize(&ok_req), Decision::Deny);
}

#[test]
fn snapshot_consume_is_single_use_and_subscribe_requires_read() {
    let mut set = GrantSet::new();
    let snap = GrantId("g-snap-0924z".to_owned());
    let mut g = grant_for(
        "g-snap-0924z",
        Subject::Identity("alice".to_owned()),
        BTreeSet::from([Scope::Object("doc-snap".to_owned())]),
        BTreeSet::from([Operation::Read]),
    );
    g.duration = Duration::SnapshotOnce;
    set.insert_root(g).unwrap();

    assert_eq!(set.consumed_count(), 0);
    assert!(set.consume_snapshot(&snap));
    // On current main consume_snapshot() returns whether the grant is a
    // known snapshot_once grant (lib.rs docs), not whether this call was
    // the consuming one; single use is enforced by authorize() denying the
    // consumed grant, and the consumed set still holds it once.
    assert!(set.consume_snapshot(&snap));
    assert_eq!(set.consumed_count(), 1);
    let alice = Requester {
        identity: "alice".to_owned(),
        groups: BTreeSet::new(),
    };
    let snap_req = AccessRequest {
        requester: Some(&alice),
        object: "doc-snap",
        collection: None,
        operation: Operation::Read,
        now: 100,
    };
    assert_eq!(set.authorize(&snap_req), Decision::Deny);

    let mut invalid = grant_for(
        "g-sub-only",
        Subject::Identity("alice".to_owned()),
        BTreeSet::from([Scope::Object("doc-snap".to_owned())]),
        BTreeSet::from([Operation::Subscribe]),
    );
    assert_eq!(invalid.validate(), Err(GrantError::SubscribeWithoutRead));
    invalid.operations.insert(Operation::Read);
    assert!(invalid.validate().is_ok());
}

#[test]
fn unlisted_publication_resolves_directly_but_is_omitted_from_public_listing() {
    assert_eq!(UNLISTED_LABEL, "anyone with the link");

    let mut grants = GrantSet::new();
    let mut pubs = Publications::new("owner-0924z");
    let share = ShareId::mint([9u8; 32]);

    let mut scope = BTreeMap::new();
    scope.insert(Scope::Object("note-unlisted".to_owned()), ClassLevel(1));

    let req = PublishRequest {
        scope,
        subscribe: false,
        duration: Duration::ExpiresAt(500),
        discovery: DiscoveryMode::Unlisted,
        ceiling: ClassLevel(1),
        owner_ceiling: ClassLevel(2),
        title: "Unlisted Note".to_owned(),
        description: "Direct link only".to_owned(),
        now: 100,
    };
    let rec = pubs.publish(&mut grants, share.clone(), req).unwrap();
    assert!(rec.may_emit(ClassLevel(1)));
    assert!(!rec.may_emit(ClassLevel(2)));

    // Resolvable while live, excluded from public listing, and unresolvable after expiry.
    assert!(pubs.resolve(&share, &grants, 250).is_some());
    assert!(pubs.listing(&grants, 250).is_empty());
    assert!(pubs.resolve(&share, &grants, 501).is_none());
}
