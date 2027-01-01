//! Integration tests for `id-grants` snapshot persistence diagnostics and
//! public-share ceiling/replay enforcement (`Refs #5799`, `Refs #5802`, `Refs #14790`).

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;

use id_grants::persist::{GrantSetSnapshot, LoadError, SNAPSHOT_FORMAT};
use id_grants::publication::{
    ClassLevel, DiscoveryMode, Publications, PublishError, PublishRequest, ShareId, UNLISTED_LABEL,
    UNPUBLISH_NOTICE,
};
use id_grants::{Delegation, Duration, Grant, GrantId, GrantSet, Operation, Scope, Subject};

fn sample_root_grant(id: &str, duration: Duration) -> Grant {
    Grant {
        id: GrantId(String::from(id)),
        issuer: String::from("owner-alice"),
        subject: Subject::Identity(String::from("reader-bob")),
        scopes: BTreeSet::from([Scope::Object(String::from("obj-1"))]),
        operations: BTreeSet::from([Operation::Read]),
        duration,
        delegation: Delegation::default(),
        parent: None,
    }
}

#[test]
fn snapshot_counts_and_load_error_codes_are_enforced() -> Result<(), Box<dyn Error>> {
    let mut set = GrantSet::new();
    let root = sample_root_grant("g-root", Duration::Standing);
    set.insert_root(root.clone())?;
    assert!(set.revoke(&GrantId(String::from("g-root"))));

    let snap = set.to_snapshot();
    assert!(snap.is_supported_format());
    assert!(!snap.is_empty());
    assert_eq!(snap.grant_count(), 1);
    assert_eq!(snap.root_count(), 1);
    assert_eq!(snap.delegated_count(), 0);
    assert_eq!(snap.revoked_count(), 1);
    assert_eq!(snap.consumed_count(), 0);

    let reloaded = GrantSet::from_snapshot(snap.clone())?;
    assert_eq!(reloaded.to_snapshot(), snap);

    // Unknown format
    let mut bad_fmt = snap.clone();
    bad_fmt.format = SNAPSHOT_FORMAT + 99;
    assert!(!bad_fmt.is_supported_format());
    let err_fmt = GrantSet::from_snapshot(bad_fmt);
    assert!(matches!(
        err_fmt,
        Err(LoadError::UnknownFormat(v)) if v == SNAPSHOT_FORMAT + 99
    ));
    if let Err(err) = err_fmt {
        assert_eq!(err.code(), "unknown_format");
        assert_eq!(err.grant_id(), None);
    }

    // Duplicate ID
    let mut dup = snap.clone();
    dup.grants.push(root.clone());
    let err_dup = GrantSet::from_snapshot(dup);
    assert!(matches!(err_dup, Err(LoadError::DuplicateId(_))));
    if let Err(err) = err_dup {
        assert_eq!(err.code(), "duplicate_id");
        assert_eq!(err.grant_id(), Some(&GrantId(String::from("g-root"))));
    }

    // Unknown parent
    let mut orphan = sample_root_grant("g-orphan", Duration::Standing);
    orphan.parent = Some(GrantId(String::from("g-missing")));
    let mut orphan_snap = GrantSet::new().to_snapshot();
    orphan_snap.grants.push(orphan);
    let err_parent = GrantSet::from_snapshot(orphan_snap);
    assert!(matches!(err_parent, Err(LoadError::UnknownParent(_))));
    if let Err(err) = err_parent {
        assert_eq!(err.code(), "unknown_parent");
        assert_eq!(err.grant_id(), Some(&GrantId(String::from("g-orphan"))));
    }

    // Unknown revoked ID
    let mut bad_revoked = snap.clone();
    bad_revoked
        .revoked
        .insert(GrantId(String::from("g-nonexistent")));
    let err_unknown = GrantSet::from_snapshot(bad_revoked);
    assert!(matches!(err_unknown, Err(LoadError::UnknownId(_))));
    if let Err(err) = err_unknown {
        assert_eq!(err.code(), "unknown_id");
        assert_eq!(
            err.grant_id(),
            Some(&GrantId(String::from("g-nonexistent")))
        );
    }

    // Consumed ID on a non-SnapshotOnce grant
    let mut bad_consumed = snap;
    bad_consumed
        .consumed
        .insert(GrantId(String::from("g-root")));
    let err_not_once = GrantSet::from_snapshot(bad_consumed);
    assert!(matches!(err_not_once, Err(LoadError::NotSnapshotOnce(_))));
    if let Err(err) = err_not_once {
        assert_eq!(err.code(), "not_snapshot_once");
        assert_eq!(err.grant_id(), Some(&GrantId(String::from("g-root"))));
    }

    let empty_snap = GrantSetSnapshot {
        format: SNAPSHOT_FORMAT,
        grants: Vec::new(),
        revoked: BTreeSet::new(),
        consumed: BTreeSet::new(),
    };
    assert!(empty_snap.is_empty());
    Ok(())
}

#[test]
fn share_id_strict_parsing_and_publication_constants() {
    let minted = ShareId::mint([0x5a_u8; 32]);
    assert_eq!(minted.as_str().len(), 64);
    assert_eq!(ShareId::parse(minted.as_str()), Some(minted));

    // Reject uppercase, wrong length, and non-hex characters.
    assert_eq!(ShareId::parse(&"5A".repeat(32)), None);
    assert_eq!(ShareId::parse(&"5a".repeat(31)), None);
    assert_eq!(ShareId::parse(&format!("{}z", "a".repeat(63))), None);

    assert_eq!(UNLISTED_LABEL, "anyone with the link");
    assert!(UNPUBLISH_NOTICE.contains("Unpublishing stops new access"));
}

#[test]
fn publications_enforce_ceilings_replay_and_unpublish_retirement() -> Result<(), Box<dyn Error>> {
    let mut grants = GrantSet::new();
    let mut books = Publications::new("owner-alice");

    // Empty scope rejected.
    let share_empty = ShareId::mint([0x01_u8; 32]);
    let req_empty = PublishRequest {
        scope: BTreeMap::new(),
        subscribe: false,
        duration: Duration::Standing,
        discovery: DiscoveryMode::Unlisted,
        ceiling: ClassLevel(2),
        owner_ceiling: ClassLevel(3),
        title: String::from("Empty"),
        description: String::from("None"),
        now: 1_700_000_000,
    };
    assert_eq!(
        books.publish(&mut grants, share_empty, req_empty),
        Err(PublishError::EmptyScope)
    );

    // Share ceiling above owner ceiling rejected.
    let share_high = ShareId::mint([0x02_u8; 32]);
    let req_high = PublishRequest {
        scope: BTreeMap::from([(Scope::Object(String::from("doc-1")), ClassLevel(1))]),
        subscribe: false,
        duration: Duration::Standing,
        discovery: DiscoveryMode::Listed,
        ceiling: ClassLevel(5),
        owner_ceiling: ClassLevel(3),
        title: String::from("Too High"),
        description: String::from("Exceeds owner"),
        now: 1_700_000_000,
    };
    assert_eq!(
        books.publish(&mut grants, share_high, req_high),
        Err(PublishError::CeilingAboveOwner)
    );

    // Item classified above share ceiling rejected.
    let share_above = ShareId::mint([0x03_u8; 32]);
    let sensitive_scope = Scope::Object(String::from("secret-doc"));
    let req_above = PublishRequest {
        scope: BTreeMap::from([(sensitive_scope.clone(), ClassLevel(3))]),
        subscribe: false,
        duration: Duration::Standing,
        discovery: DiscoveryMode::Unlisted,
        ceiling: ClassLevel(2),
        owner_ceiling: ClassLevel(3),
        title: String::from("Classified"),
        description: String::from("Too sensitive"),
        now: 1_700_000_000,
    };
    assert_eq!(
        books.publish(&mut grants, share_above, req_above),
        Err(PublishError::AboveCeiling(sensitive_scope))
    );

    // Valid publish succeeds, emits only up to ceiling, rejects replay, and retires on unpublish.
    let share_ok = ShareId::mint([0x04_u8; 32]);
    let req_ok = PublishRequest {
        scope: BTreeMap::from([(Scope::Collection(String::from("col-pub")), ClassLevel(2))]),
        subscribe: true,
        duration: Duration::Standing,
        discovery: DiscoveryMode::Listed,
        ceiling: ClassLevel(2),
        owner_ceiling: ClassLevel(3),
        title: String::from("Public Notes"),
        description: String::from("Read + subscribe"),
        now: 1_700_000_100,
    };
    let rec = books.publish(&mut grants, share_ok.clone(), req_ok.clone())?;
    assert!(rec.may_emit(ClassLevel(1)));
    assert!(rec.may_emit(ClassLevel(2)));
    assert!(!rec.may_emit(ClassLevel(3)));
    assert!(rec.operations.contains(&Operation::Read));
    assert!(rec.operations.contains(&Operation::Subscribe));
    assert_eq!(rec.unpublished_at, None);

    // Reusing an already-minted ShareId is rejected.
    assert_eq!(
        books.publish(&mut grants, share_ok.clone(), req_ok.clone()),
        Err(PublishError::IdentifierUsed)
    );

    // Unpublish retires the share; second unpublish returns false; retired ID cannot be reused.
    assert!(books.unpublish(&mut grants, &share_ok, 1_700_000_200));
    assert!(!books.unpublish(&mut grants, &share_ok, 1_700_000_300));
    assert_eq!(
        books.publish(&mut grants, share_ok, req_ok),
        Err(PublishError::IdentifierUsed)
    );
    Ok(())
}
