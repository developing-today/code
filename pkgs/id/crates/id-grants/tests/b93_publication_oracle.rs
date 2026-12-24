#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_grants::{
    ClassLevel, DiscoveryMode, Duration, GrantSet, Publications, PublishError, PublishRequest,
    Scope, ShareId, UNLISTED_LABEL, UNPUBLISH_NOTICE,
};

#[test]
fn publish_resolve_listing_and_unpublish_lifecycle() {
    let mut grants = GrantSet::new();
    let mut pubs = Publications::new("owner-1");
    let share = ShareId::mint([1u8; 32]);

    let req = PublishRequest {
        scope: BTreeMap::from([(Scope::Object("doc-1".to_owned()), ClassLevel(1))]),
        subscribe: true,
        duration: Duration::Standing,
        discovery: DiscoveryMode::Listed,
        ceiling: ClassLevel(2),
        owner_ceiling: ClassLevel(3),
        title: "Public Spec".to_owned(),
        description: "Readable by all".to_owned(),
        now: 1_000,
    };
    let rec = pubs.publish(&mut grants, share.clone(), req).unwrap();
    assert!(rec.may_emit(ClassLevel(2)));
    assert!(!rec.may_emit(ClassLevel(3)));

    let manifest = pubs.resolve(&share, &grants, 1_100).unwrap();
    assert_eq!(manifest.title, "Public Spec");
    assert_eq!(pubs.listing(&grants, 1_100).len(), 1);

    assert!(pubs.unpublish(&mut grants, &share, 1_200));
    assert!(pubs.resolve(&share, &grants, 1_300).is_none());
    assert!(pubs.listing(&grants, 1_300).is_empty());
    assert!(!UNPUBLISH_NOTICE.is_empty());
    assert_eq!(UNLISTED_LABEL, "anyone with the link");
}

#[test]
fn publish_refuses_empty_scope_and_ceiling_violations() {
    let mut grants = GrantSet::new();
    let mut pubs = Publications::new("owner-1");

    let empty = PublishRequest {
        scope: BTreeMap::new(),
        subscribe: false,
        duration: Duration::Standing,
        discovery: DiscoveryMode::Unlisted,
        ceiling: ClassLevel(1),
        owner_ceiling: ClassLevel(2),
        title: "Empty".to_owned(),
        description: String::new(),
        now: 10,
    };
    assert_eq!(
        pubs.publish(&mut grants, ShareId::mint([2u8; 32]), empty),
        Err(PublishError::EmptyScope)
    );

    let above_owner = PublishRequest {
        scope: BTreeMap::from([(Scope::Object("d".to_owned()), ClassLevel(1))]),
        subscribe: false,
        duration: Duration::Standing,
        discovery: DiscoveryMode::Unlisted,
        ceiling: ClassLevel(5),
        owner_ceiling: ClassLevel(2),
        title: "Too High".to_owned(),
        description: String::new(),
        now: 10,
    };
    assert_eq!(
        pubs.publish(&mut grants, ShareId::mint([3u8; 32]), above_owner),
        Err(PublishError::CeilingAboveOwner)
    );

    let item_above_ceiling = PublishRequest {
        scope: BTreeMap::from([(Scope::Object("secret".to_owned()), ClassLevel(3))]),
        subscribe: false,
        duration: Duration::Standing,
        discovery: DiscoveryMode::Unlisted,
        ceiling: ClassLevel(2),
        owner_ceiling: ClassLevel(3),
        title: "Leaky".to_owned(),
        description: String::new(),
        now: 10,
    };
    assert_eq!(
        pubs.publish(&mut grants, ShareId::mint([4u8; 32]), item_above_ceiling),
        Err(PublishError::AboveCeiling(Scope::Object(
            "secret".to_owned()
        )))
    );
}

#[test]
fn share_id_cannot_be_reused_after_unpublish() {
    let mut grants = GrantSet::new();
    let mut pubs = Publications::new("owner-1");
    let share = ShareId::mint([9u8; 32]);

    let make_req = || PublishRequest {
        scope: BTreeMap::from([(Scope::Object("doc-a".to_owned()), ClassLevel(1))]),
        subscribe: false,
        duration: Duration::Standing,
        discovery: DiscoveryMode::Unlisted,
        ceiling: ClassLevel(1),
        owner_ceiling: ClassLevel(1),
        title: "Unlisted".to_owned(),
        description: String::new(),
        now: 50,
    };
    pubs.publish(&mut grants, share.clone(), make_req())
        .unwrap();
    assert!(pubs.listing(&grants, 50).is_empty());
    assert!(pubs.unpublish(&mut grants, &share, 60));
    assert_eq!(
        pubs.publish(&mut grants, share, make_req()),
        Err(PublishError::IdentifierUsed)
    );
}
