//! Scale, snapshot persistence, delegation-depth, and publication lifecycle
//! regression suite for `id-grants` (Refs #14790, #5799, #5802, #14781).

use std::collections::{BTreeMap, BTreeSet};

use id_grants::{
    AccessRequest, ClassLevel, Decision, Delegation, DiscoveryMode, Duration, Grant, GrantError,
    GrantId, GrantSet, GrantSetSnapshot, LoadError, MAX_DELEGATION_DEPTH, Operation, Publications,
    PublishError, PublishRequest, Requester, SNAPSHOT_FORMAT, Scope, ShareId, Subject,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn requester(identity: &str, groups: &[&str]) -> Requester {
    Requester {
        identity: identity.to_owned(),
        groups: groups.iter().map(|g| (*g).to_owned()).collect(),
    }
}

fn make_root_grant(
    id: &str,
    issuer: &str,
    subject: Subject,
    scopes: &[Scope],
    ops: &[Operation],
    duration: Duration,
    delegation: Delegation,
) -> Grant {
    Grant {
        id: GrantId(id.to_owned()),
        issuer: issuer.to_owned(),
        subject,
        scopes: scopes.iter().cloned().collect(),
        operations: ops.iter().copied().collect(),
        duration,
        delegation,
        parent: None,
    }
}

#[test]
fn snapshot_roundtrip_reorders_out_of_order_delegation_chains_and_preserves_counts() -> TestResult {
    let mut set = GrantSet::new();
    let root = make_root_grant(
        "g-root",
        "owner-1",
        Subject::Group("team-eng".to_owned()),
        &[
            Scope::Object("doc-a".to_owned()),
            Scope::Collection("col-1".to_owned()),
        ],
        &[Operation::Read, Operation::Subscribe, Operation::Append],
        Duration::ExpiresAt(2_000),
        Delegation {
            may_delegate: true,
            may_redelegate: true,
        },
    );
    set.insert_root(root)?;

    let alice = requester("alice", &["team-eng"]);
    let child = Grant {
        id: GrantId("g-child".to_owned()),
        issuer: "alice".to_owned(),
        subject: Subject::Identity("bob".to_owned()),
        scopes: BTreeSet::from([Scope::Object("doc-a".to_owned())]),
        operations: BTreeSet::from([Operation::Read, Operation::Subscribe]),
        duration: Duration::ExpiresAt(1_500),
        delegation: Delegation {
            may_delegate: true,
            may_redelegate: false,
        },
        parent: Some(GrantId("g-root".to_owned())),
    };
    set.insert_delegated(child, &alice, 100)?;

    let bob = requester("bob", &[]);
    let grandchild = Grant {
        id: GrantId("g-grandchild".to_owned()),
        issuer: "bob".to_owned(),
        subject: Subject::Identity("carol".to_owned()),
        scopes: BTreeSet::from([Scope::Object("doc-a".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::ExpiresAt(1_200),
        delegation: Delegation::default(),
        parent: Some(GrantId("g-child".to_owned())),
    };
    set.insert_delegated(grandchild, &bob, 100)?;

    let once = make_root_grant(
        "g-once",
        "owner-1",
        Subject::Identity("dave".to_owned()),
        &[Scope::Object("doc-b".to_owned())],
        &[Operation::Read],
        Duration::SnapshotOnce,
        Delegation::default(),
    );
    set.insert_root(once)?;
    assert!(set.consume_snapshot(&GrantId("g-once".to_owned())));

    let revoked_root = make_root_grant(
        "g-revoked",
        "owner-1",
        Subject::Identity("erin".to_owned()),
        &[Scope::Object("doc-c".to_owned())],
        &[Operation::Read],
        Duration::Standing,
        Delegation::default(),
    );
    set.insert_root(revoked_root)?;
    assert!(set.revoke(&GrantId("g-revoked".to_owned())));

    let mut snap = set.to_snapshot();
    assert!(snap.is_supported_format());
    assert_eq!(snap.grant_count(), 5);
    assert_eq!(snap.root_count(), 3);
    assert_eq!(snap.delegated_count(), 2);
    assert_eq!(snap.revoked_count(), 1);
    assert_eq!(snap.consumed_count(), 1);

    // Reverse grants order so children appear before parents, then JSON roundtrip.
    snap.grants.reverse();
    let wire = serde_json::to_string(&snap)?;
    let decoded: GrantSetSnapshot = serde_json::from_str(&wire)?;
    let reloaded = GrantSet::from_snapshot(decoded)?;

    assert_eq!(reloaded.len(), set.len());
    assert_eq!(reloaded.revoked_count(), 1);
    assert_eq!(reloaded.consumed_count(), 1);
    assert_eq!(reloaded.live_count(500), 3);

    let carol = requester("carol", &[]);
    let carol_req = AccessRequest {
        requester: Some(&carol),
        object: "doc-a",
        collection: None,
        operation: Operation::Read,
        now: 1_200,
    };
    assert_eq!(
        reloaded.authorize(&carol_req),
        Decision::Allow(GrantId("g-grandchild".to_owned()))
    );
    assert_eq!(
        reloaded.authorize_rooted_in(&carol_req, "owner-1"),
        Decision::Allow(GrantId("g-grandchild".to_owned()))
    );
    assert_eq!(
        reloaded.authorize_rooted_in(&carol_req, "wrong-owner"),
        Decision::Deny
    );
    Ok(())
}

#[test]
fn snapshot_load_rejects_every_corrupted_variant_atomically() {
    let valid_root = make_root_grant(
        "g-1",
        "owner-1",
        Subject::Identity("alice".to_owned()),
        &[Scope::Object("doc-1".to_owned())],
        &[Operation::Read],
        Duration::ExpiresAt(500),
        Delegation {
            may_delegate: true,
            may_redelegate: false,
        },
    );

    // 1. UnknownFormat
    let bad_fmt = GrantSetSnapshot {
        format: SNAPSHOT_FORMAT + 1,
        grants: Vec::new(),
        revoked: BTreeSet::new(),
        consumed: BTreeSet::new(),
    };
    let err = GrantSet::from_snapshot(bad_fmt);
    assert_eq!(err, Err(LoadError::UnknownFormat(SNAPSHOT_FORMAT + 1)));
    if let Err(e) = err {
        assert_eq!(e.code(), "unknown_format");
        assert_eq!(e.grant_id(), None);
    }

    // 2. DuplicateId
    let dup = GrantSetSnapshot {
        format: SNAPSHOT_FORMAT,
        grants: vec![valid_root.clone(), valid_root.clone()],
        revoked: BTreeSet::new(),
        consumed: BTreeSet::new(),
    };
    assert_eq!(
        GrantSet::from_snapshot(dup),
        Err(LoadError::DuplicateId(GrantId("g-1".to_owned())))
    );

    // 3. UnknownParent (cyclic parent chain)
    let cyc_a = Grant {
        id: GrantId("cyc-a".to_owned()),
        parent: Some(GrantId("cyc-b".to_owned())),
        ..valid_root.clone()
    };
    let cyc_b = Grant {
        id: GrantId("cyc-b".to_owned()),
        parent: Some(GrantId("cyc-a".to_owned())),
        ..valid_root.clone()
    };
    let cyc = GrantSetSnapshot {
        format: SNAPSHOT_FORMAT,
        grants: vec![cyc_a, cyc_b],
        revoked: BTreeSet::new(),
        consumed: BTreeSet::new(),
    };
    assert_eq!(
        GrantSet::from_snapshot(cyc),
        Err(LoadError::UnknownParent(GrantId("cyc-a".to_owned())))
    );

    // 4. Invalid (attenuation violation: child outlives parent expiry)
    let bad_child = Grant {
        id: GrantId("g-child-late".to_owned()),
        issuer: "alice".to_owned(),
        subject: Subject::Identity("bob".to_owned()),
        scopes: BTreeSet::from([Scope::Object("doc-1".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::ExpiresAt(999),
        delegation: Delegation::default(),
        parent: Some(GrantId("g-1".to_owned())),
    };
    let late_snap = GrantSetSnapshot {
        format: SNAPSHOT_FORMAT,
        grants: vec![valid_root.clone(), bad_child],
        revoked: BTreeSet::new(),
        consumed: BTreeSet::new(),
    };
    assert_eq!(
        GrantSet::from_snapshot(late_snap),
        Err(LoadError::Invalid(
            GrantId("g-child-late".to_owned()),
            GrantError::LaterExpiry,
        ))
    );

    // 5. UnknownId in revoked set
    let unknown_rev = GrantSetSnapshot {
        format: SNAPSHOT_FORMAT,
        grants: vec![valid_root.clone()],
        revoked: BTreeSet::from([GrantId("ghost".to_owned())]),
        consumed: BTreeSet::new(),
    };
    assert_eq!(
        GrantSet::from_snapshot(unknown_rev),
        Err(LoadError::UnknownId(GrantId("ghost".to_owned())))
    );

    // 6. NotSnapshotOnce in consumed set
    let not_once = GrantSetSnapshot {
        format: SNAPSHOT_FORMAT,
        grants: vec![valid_root],
        revoked: BTreeSet::new(),
        consumed: BTreeSet::from([GrantId("g-1".to_owned())]),
    };
    assert_eq!(
        GrantSet::from_snapshot(not_once),
        Err(LoadError::NotSnapshotOnce(GrantId("g-1".to_owned())))
    );
}

#[test]
fn delegation_depth_limit_and_cascading_revocation_at_scale() -> TestResult {
    let mut set = GrantSet::new();
    let root = make_root_grant(
        "d-00",
        "owner-0",
        Subject::Identity("user-0".to_owned()),
        &[Scope::Object("obj-chain".to_owned())],
        &[Operation::Read],
        Duration::Standing,
        Delegation {
            may_delegate: true,
            may_redelegate: true,
        },
    );
    set.insert_root(root)?;

    // Build a sibling branch at depth 1 that must stay alive when the deep chain is revoked.
    let u0 = requester("user-0", &[]);
    let sibling = Grant {
        id: GrantId("sibling-1".to_owned()),
        issuer: "user-0".to_owned(),
        subject: Subject::Identity("sibling-user".to_owned()),
        scopes: BTreeSet::from([Scope::Object("obj-chain".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::Standing,
        delegation: Delegation::default(),
        parent: Some(GrantId("d-00".to_owned())),
    };
    set.insert_delegated(sibling, &u0, 10)?;

    // Build deep chain from depth 1 through MAX_DELEGATION_DEPTH (64).
    for depth in 1..=MAX_DELEGATION_DEPTH {
        let prev_user = format!("user-{}", depth - 1);
        let next_user = format!("user-{depth}");
        let delegator = requester(&prev_user, &[]);
        let child = Grant {
            id: GrantId(format!("d-{depth:02}")),
            issuer: prev_user,
            subject: Subject::Identity(next_user),
            scopes: BTreeSet::from([Scope::Object("obj-chain".to_owned())]),
            operations: BTreeSet::from([Operation::Read]),
            duration: Duration::Standing,
            delegation: Delegation {
                may_delegate: true,
                may_redelegate: true,
            },
            parent: Some(GrantId(format!("d-{:02}", depth - 1))),
        };
        set.insert_delegated(child, &delegator, 10)?;
    }

    // Depth MAX_DELEGATION_DEPTH + 1 (65) must be rejected.
    let last_user = format!("user-{MAX_DELEGATION_DEPTH}");
    let too_deep_delegator = requester(&last_user, &[]);
    let too_deep = Grant {
        id: GrantId("d-overflow".to_owned()),
        issuer: last_user.clone(),
        subject: Subject::Identity("user-overflow".to_owned()),
        scopes: BTreeSet::from([Scope::Object("obj-chain".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::Standing,
        delegation: Delegation::default(),
        parent: Some(GrantId(format!("d-{MAX_DELEGATION_DEPTH:02}"))),
    };
    assert_eq!(
        set.insert_delegated(too_deep, &too_deep_delegator, 10),
        Err(GrantError::UnknownParent)
    );

    // Leaf at depth 64 authorizes before revocation.
    let leaf_req = AccessRequest {
        requester: Some(&too_deep_delegator),
        object: "obj-chain",
        collection: None,
        operation: Operation::Read,
        now: 10,
    };
    assert_eq!(
        set.authorize(&leaf_req),
        Decision::Allow(GrantId(format!("d-{MAX_DELEGATION_DEPTH:02}")))
    );

    // Revoking interior ancestor d-20 cascades denial to depth 64 while sibling stays live.
    assert!(set.revoke(&GrantId("d-20".to_owned())));
    assert_eq!(set.authorize(&leaf_req), Decision::Deny);
    assert!(!set.is_live(&GrantId(format!("d-{MAX_DELEGATION_DEPTH:02}")), 10));

    let sib_user = requester("sibling-user", &[]);
    let sib_req = AccessRequest {
        requester: Some(&sib_user),
        object: "obj-chain",
        collection: None,
        operation: Operation::Read,
        now: 10,
    };
    assert_eq!(
        set.authorize(&sib_req),
        Decision::Allow(GrantId("sibling-1".to_owned()))
    );
    Ok(())
}

#[test]
fn publication_lifecycle_publish_resolve_listing_unpublish_purge_and_id_never_reused() -> TestResult
{
    let mut grants = GrantSet::new();
    let mut book = Publications::new("owner-pub");

    let listed_id = ShareId::mint([0x22; 32]);
    let unlisted_id = ShareId::mint([0x33; 32]);
    assert_eq!(ShareId::parse(listed_id.as_str()), Some(listed_id.clone()));
    assert_eq!(ShareId::parse("not-valid-hex"), None);

    let listed_req = PublishRequest {
        scope: BTreeMap::from([(Scope::Object("pub-doc-1".to_owned()), ClassLevel(1))]),
        subscribe: true,
        duration: Duration::ExpiresAt(5_000),
        discovery: DiscoveryMode::Listed,
        ceiling: ClassLevel(2),
        owner_ceiling: ClassLevel(3),
        title: "Listed Notes".to_owned(),
        description: "Publicly listed".to_owned(),
        now: 1_000,
    };
    let rec = book.publish(&mut grants, listed_id.clone(), listed_req)?;
    assert!(rec.may_emit(ClassLevel(2)));
    assert!(!rec.may_emit(ClassLevel(3)));

    let unlisted_req = PublishRequest {
        scope: BTreeMap::from([(Scope::Object("pub-doc-2".to_owned()), ClassLevel(0))]),
        subscribe: false,
        duration: Duration::Standing,
        discovery: DiscoveryMode::Unlisted,
        ceiling: ClassLevel(1),
        owner_ceiling: ClassLevel(3),
        title: "Unlisted Notes".to_owned(),
        description: "Link only".to_owned(),
        now: 1_000,
    };
    book.publish(&mut grants, unlisted_id.clone(), unlisted_req)?;

    // Both resolve, but only Listed appears in listing().
    let manifest = book.resolve(&listed_id, &grants, 2_000);
    assert!(manifest.is_some());
    assert!(book.resolve(&unlisted_id, &grants, 2_000).is_some());
    let listing = book.listing(&grants, 2_000);
    assert_eq!(listing.len(), 1);
    assert_eq!(listing[0].share, listed_id);

    // After expiry of listed_id (5_001), resolve and listing both drop it.
    assert_eq!(book.resolve(&listed_id, &grants, 5_001), None);
    assert!(book.listing(&grants, 5_001).is_empty());

    // Unpublish retires the record and revokes its grant; audit still holds it until purge.
    assert!(book.unpublish(&mut grants, &unlisted_id, 2_500));
    assert!(!book.unpublish(&mut grants, &unlisted_id, 2_600));
    assert_eq!(book.resolve(&unlisted_id, &grants, 2_500), None);
    assert_eq!(book.audit().count(), 2);

    // Purging drops retired record from audit, yet identifier remains permanently used.
    assert!(book.purge(&unlisted_id));
    assert!(!book.purge(&unlisted_id));
    assert_eq!(book.audit().count(), 1);

    let reuse_req = PublishRequest {
        scope: BTreeMap::from([(Scope::Object("pub-doc-3".to_owned()), ClassLevel(0))]),
        subscribe: false,
        duration: Duration::Standing,
        discovery: DiscoveryMode::Listed,
        ceiling: ClassLevel(0),
        owner_ceiling: ClassLevel(3),
        title: "Reuse Attempt".to_owned(),
        description: "Must fail".to_owned(),
        now: 3_000,
    };
    assert_eq!(
        book.publish(&mut grants, unlisted_id, reuse_req),
        Err(PublishError::IdentifierUsed)
    );
    Ok(())
}

#[test]
fn publication_refuses_ceiling_violations_and_leaves_grant_set_unchanged() {
    let mut grants = GrantSet::new();
    let mut book = Publications::new("owner-guard");

    let empty_req = PublishRequest {
        scope: BTreeMap::new(),
        subscribe: false,
        duration: Duration::Standing,
        discovery: DiscoveryMode::Unlisted,
        ceiling: ClassLevel(1),
        owner_ceiling: ClassLevel(2),
        title: "Empty".to_owned(),
        description: "No scope".to_owned(),
        now: 10,
    };
    assert_eq!(
        book.publish(&mut grants, ShareId::mint([0x41; 32]), empty_req),
        Err(PublishError::EmptyScope)
    );

    let above_owner_req = PublishRequest {
        scope: BTreeMap::from([(Scope::Object("d1".to_owned()), ClassLevel(1))]),
        subscribe: false,
        duration: Duration::Standing,
        discovery: DiscoveryMode::Unlisted,
        ceiling: ClassLevel(4),
        owner_ceiling: ClassLevel(2),
        title: "Above Owner".to_owned(),
        description: "Too high".to_owned(),
        now: 10,
    };
    assert_eq!(
        book.publish(&mut grants, ShareId::mint([0x42; 32]), above_owner_req),
        Err(PublishError::CeilingAboveOwner)
    );

    let above_ceiling_req = PublishRequest {
        scope: BTreeMap::from([(Scope::Object("secret-doc".to_owned()), ClassLevel(3))]),
        subscribe: false,
        duration: Duration::Standing,
        discovery: DiscoveryMode::Listed,
        ceiling: ClassLevel(2),
        owner_ceiling: ClassLevel(5),
        title: "Above Ceiling".to_owned(),
        description: "Classified item".to_owned(),
        now: 10,
    };
    assert_eq!(
        book.publish(&mut grants, ShareId::mint([0x43; 32]), above_ceiling_req),
        Err(PublishError::AboveCeiling(Scope::Object(
            "secret-doc".to_owned()
        )))
    );

    assert!(grants.is_empty());
    assert_eq!(book.audit().count(), 0);
}

#[test]
fn multi_tenant_scale_authorization_expiry_and_snapshot_once_consumption() -> TestResult {
    let mut set = GrantSet::new();

    for idx in 0..200_u64 {
        let (subject, duration, scope) = match idx % 3 {
            0 => (
                Subject::Identity(format!("id-{idx}")),
                Duration::ExpiresAt(1_000 + idx),
                Scope::Object(format!("obj-{idx}")),
            ),
            1 => (
                Subject::Group(format!("grp-{}", idx % 10)),
                Duration::Standing,
                Scope::Collection(format!("col-{}", idx % 20)),
            ),
            _ => (
                Subject::Public,
                Duration::SnapshotOnce,
                Scope::Object(format!("pub-once-{idx}")),
            ),
        };
        let grant = make_root_grant(
            &format!("scale-{idx:03}"),
            "tenant-owner",
            subject,
            &[scope],
            &[Operation::Read],
            duration,
            Delegation::default(),
        );
        set.insert_root(grant)?;
    }

    assert_eq!(set.len(), 200);
    assert_eq!(set.live_count(1_000), 200);

    // Exact inclusive expiry check for idx=0 (ExpiresAt(1_000)).
    let u0 = requester("id-0", &[]);
    let at_boundary = AccessRequest {
        requester: Some(&u0),
        object: "obj-0",
        collection: None,
        operation: Operation::Read,
        now: 1_000,
    };
    let past_boundary = AccessRequest {
        now: 1_001,
        ..at_boundary
    };
    assert_eq!(
        set.authorize(&at_boundary),
        Decision::Allow(GrantId("scale-000".to_owned()))
    );
    assert_eq!(set.authorize(&past_boundary), Decision::Deny);

    // Anonymous SnapshotOnce check: allows once, denies after consume_snapshot.
    let anon_req = AccessRequest {
        requester: None,
        object: "pub-once-2",
        collection: None,
        operation: Operation::Read,
        now: 1_500,
    };
    assert_eq!(
        set.authorize(&anon_req),
        Decision::Allow(GrantId("scale-002".to_owned()))
    );
    assert!(set.consume_snapshot(&GrantId("scale-002".to_owned())));
    assert_eq!(set.authorize(&anon_req), Decision::Deny);

    // At now=2_000, all 67 ExpiresAt grants (idx = 0, 3, ..., 198) have expired,
    // plus 1 consumed SnapshotOnce grant => 200 - 67 - 1 = 132 live grants.
    assert_eq!(set.live_count(2_000), 132);
    Ok(())
}
