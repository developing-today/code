//! Scale, snapshot persistence, revocation, and expiry-boundary regression tests
//! for `id-grants` (Refs #5799, #14790, #5802).
//!
//! Verifies deterministic authorization and JSON snapshot roundtripping across a
//! multi-grant set mixing `Standing`, `ExpiresAt`, and `SnapshotOnce` durations
//! alongside `Subject::Identity` and `Subject::Public` grants, partial revocations,
//! and snapshot consumption accounting.

use std::collections::BTreeSet;

use id_grants::{
    AccessRequest, Decision, Delegation, Duration, Grant, GrantError, GrantId, GrantSet,
    GrantSetSnapshot, LoadError, MAX_DELEGATION_DEPTH, Operation, Requester, SNAPSHOT_FORMAT,
    Scope, Subject,
};

fn build_grant(id: String, subject: Subject, object: String, duration: Duration) -> Grant {
    Grant {
        id: GrantId(id),
        issuer: "owner-cloud".to_owned(),
        subject,
        scopes: BTreeSet::from([Scope::Object(object)]),
        operations: BTreeSet::from([Operation::Read]),
        duration,
        delegation: Delegation::default(),
        parent: None,
    }
}

#[test]
fn multi_grant_set_snapshot_roundtrip_preserves_revocation_consumption_and_expiry()
-> Result<(), String> {
    assert_eq!(SNAPSHOT_FORMAT, 1);
    assert_eq!(MAX_DELEGATION_DEPTH, 64);

    let mut set = GrantSet::new();
    for idx in 0_u64..48_u64 {
        let id = format!("g-exp-{idx}");
        let object = format!("doc-{idx}");
        let subject = if idx % 3 == 0 {
            Subject::Public
        } else {
            Subject::Identity(format!("peer-{}", idx % 4))
        };
        let duration = match idx % 3 {
            0 => Duration::Standing,
            1 => Duration::ExpiresAt(1_000 + idx),
            _ => Duration::SnapshotOnce,
        };
        set.insert_root(build_grant(id, subject, object, duration))
            .map_err(|err| format!("insert_root failed at {idx}: {err:?}"))?;
    }

    // Revoke every 6th grant and consume half of the SnapshotOnce grants.
    let mut expected_consumed = 0_usize;
    for idx in 0_u64..48_u64 {
        let gid = GrantId(format!("g-exp-{idx}"));
        if idx % 6 == 0 {
            assert!(set.revoke(&gid));
        } else if idx % 3 == 2 && idx < 24 {
            assert!(set.consume_snapshot(&gid));
            expected_consumed += 1;
        }
    }
    assert_eq!(set.consumed_count(), expected_consumed);

    // Roundtrip through JSON snapshot and verify exact structural equality.
    let snap = set.to_snapshot();
    assert_eq!(snap.format, SNAPSHOT_FORMAT);
    let encoded = serde_json::to_string(&snap)
        .map_err(|err| format!("snapshot serialization failed: {err}"))?;
    let decoded: GrantSetSnapshot = serde_json::from_str(&encoded)
        .map_err(|err| format!("snapshot deserialization failed: {err}"))?;
    let restored = GrantSet::from_snapshot(decoded)
        .map_err(|err| format!("from_snapshot failed: {err:?}"))?;
    assert_eq!(restored, set);
    assert_eq!(restored.consumed_count(), expected_consumed);

    // Verify expiry boundary on idx = 1 (ExpiresAt(1001), subject peer-1, object doc-1).
    let peer1 = Requester {
        identity: "peer-1".to_owned(),
        groups: BTreeSet::new(),
    };
    let at_boundary = AccessRequest {
        requester: Some(&peer1),
        object: "doc-1",
        collection: None,
        operation: Operation::Read,
        now: 1_001,
    };
    assert_eq!(
        restored.authorize(&at_boundary),
        Decision::Allow(GrantId("g-exp-1".to_owned()))
    );
    let past_boundary = AccessRequest {
        now: 1_002,
        ..at_boundary
    };
    assert_eq!(restored.authorize(&past_boundary), Decision::Deny);

    // Verify revoked public grant idx = 0 stays denied, while live public grant idx = 3 allows.
    let req_revoked = AccessRequest {
        requester: None,
        object: "doc-0",
        collection: None,
        operation: Operation::Read,
        now: 500,
    };
    assert_eq!(restored.authorize(&req_revoked), Decision::Deny);
    assert!(!restored.is_live(&GrantId("g-exp-0".to_owned()), 500));

    let req_public_live = AccessRequest {
        requester: None,
        object: "doc-3",
        collection: None,
        operation: Operation::Read,
        now: 500,
    };
    assert_eq!(
        restored.authorize(&req_public_live),
        Decision::Allow(GrantId("g-exp-3".to_owned()))
    );

    // Consumed snapshot idx = 2 stays denied after restore; unconsumed idx = 26 still allows.
    let peer2 = Requester {
        identity: "peer-2".to_owned(),
        groups: BTreeSet::new(),
    };
    let req_consumed = AccessRequest {
        requester: Some(&peer2),
        object: "doc-2",
        collection: None,
        operation: Operation::Read,
        now: 500,
    };
    assert_eq!(restored.authorize(&req_consumed), Decision::Deny);

    let req_unconsumed = AccessRequest {
        requester: Some(&peer2),
        object: "doc-26",
        collection: None,
        operation: Operation::Read,
        now: 500,
    };
    assert_eq!(
        restored.authorize(&req_unconsumed),
        Decision::Allow(GrantId("g-exp-26".to_owned()))
    );

    Ok(())
}

#[test]
fn snapshot_loader_rejects_unknown_versions_and_validate_enforces_operation_rules() {
    let set = GrantSet::new();
    let mut bad_zero = set.to_snapshot();
    bad_zero.format = 0;
    assert_eq!(
        GrantSet::from_snapshot(bad_zero),
        Err(LoadError::UnknownFormat(0))
    );

    let mut bad_future = set.to_snapshot();
    bad_future.format = 42;
    assert_eq!(
        GrantSet::from_snapshot(bad_future),
        Err(LoadError::UnknownFormat(42))
    );

    assert_eq!(Operation::Read.name(), "read");
    let invalid = Grant {
        id: GrantId("g-sub-only".to_owned()),
        issuer: "owner-cloud".to_owned(),
        subject: Subject::Identity("alice".to_owned()),
        scopes: BTreeSet::from([Scope::Object("doc-x".to_owned())]),
        operations: BTreeSet::from([Operation::Subscribe]),
        duration: Duration::Standing,
        delegation: Delegation::default(),
        parent: None,
    };
    assert_eq!(invalid.validate(), Err(GrantError::SubscribeWithoutRead));
}
