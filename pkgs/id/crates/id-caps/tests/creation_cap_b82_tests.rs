#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::creation_cap::{
    CreationCap, CreationGrant, CreationLedger, CreationRights, IssueError, MAX_KIND_LEN,
    MAX_NAMESPACE_LEN, NameError, Namespace, ObjectKind,
};

#[test]
fn namespace_and_object_kind_validate_bounds() {
    assert_eq!(MAX_NAMESPACE_LEN, 128);
    assert_eq!(MAX_KIND_LEN, 64);

    assert_eq!(Namespace::new(""), Err(NameError::Empty));
    assert_eq!(ObjectKind::new(""), Err(NameError::Empty));
    assert!(matches!(
        Namespace::new(&"a".repeat(MAX_NAMESPACE_LEN + 1)),
        Err(NameError::TooLong { .. })
    ));
    assert!(matches!(
        ObjectKind::new(&"k".repeat(MAX_KIND_LEN + 1)),
        Err(NameError::TooLong { .. })
    ));

    let ns = Namespace::new("world.alpha").unwrap();
    let kind = ObjectKind::new("note").unwrap();
    assert_eq!(ns.as_str(), "world.alpha");
    assert_eq!(kind.as_str(), "note");
}

#[test]
fn creation_rights_bitmask_operations() {
    assert_eq!(CreationRights::from_bits(0), Some(CreationRights::NONE));
    assert_eq!(CreationRights::from_bits(0b11), Some(CreationRights::ALL));
    assert_eq!(CreationRights::from_bits(0b100), None);
    assert_eq!(
        CreationRights::OBJECTS.union(CreationRights::LINKS),
        CreationRights::ALL
    );
    assert!(CreationRights::ALL.contains(CreationRights::OBJECTS));
    assert_eq!(CreationRights::ALL.bits(), 0b11);
}

#[test]
fn issue_rejects_empty_holder_kinds_or_rights_and_checks_expiry() {
    let ns = Namespace::new("world.alpha").unwrap();
    let kinds = BTreeSet::from([ObjectKind::new("item").unwrap()]);

    let empty_holder = CreationGrant {
        holder: String::new(),
        namespace: ns.clone(),
        kinds: kinds.clone(),
        rights: CreationRights::OBJECTS,
        quota: 5,
        expires_at: 1_000,
        nonce: 1,
    };
    assert_eq!(CreationCap::issue(empty_holder), Err(IssueError::EmptyHolder));

    let no_rights = CreationGrant {
        holder: "app-1".to_owned(),
        namespace: ns.clone(),
        kinds: kinds.clone(),
        rights: CreationRights::NONE,
        quota: 5,
        expires_at: 1_000,
        nonce: 2,
    };
    assert_eq!(CreationCap::issue(no_rights), Err(IssueError::NoRights));

    let cap = CreationCap::issue(CreationGrant {
        holder: "app-1".to_owned(),
        namespace: ns,
        kinds,
        rights: CreationRights::ALL,
        quota: 5,
        expires_at: 1_000,
        nonce: 3,
    })
    .unwrap();
    assert!(!cap.is_expired(999));
    assert!(cap.is_expired(1_000));

    let ledger = CreationLedger::new();
    assert_eq!(ledger.used(&cap.grant), 0);
    assert!(ledger.exhaustion_events().is_empty());
}
