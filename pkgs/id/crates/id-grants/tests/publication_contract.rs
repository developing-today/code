#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_grants::publication::{
    ClassLevel, DiscoveryMode, Publications, PublishError, PublishRequest, ShareId, UNLISTED_LABEL,
    UNPUBLISH_NOTICE,
};
use id_grants::{Duration, GrantSet, Scope};

#[test]
fn publications_lifecycle_and_ceiling_enforcement() {
    assert!(!UNPUBLISH_NOTICE.is_empty());
    assert_eq!(UNLISTED_LABEL, "anyone with the link");

    let mut grants = GrantSet::new();
    let mut pubs = Publications::new("owner-1");
    let share = ShareId::mint([42u8; 32]);
    assert!(!share.as_str().is_empty());

    let mut scope = BTreeMap::new();
    scope.insert(Scope::Object("page-1".to_owned()), ClassLevel(1));

    let bad_req = PublishRequest {
        scope: scope.clone(),
        subscribe: false,
        duration: Duration::Standing,
        discovery: DiscoveryMode::Listed,
        ceiling: ClassLevel(3),
        owner_ceiling: ClassLevel(2),
        title: "Too high".to_owned(),
        description: String::new(),
        now: 100,
    };
    assert_eq!(
        pubs.publish(&mut grants, share.clone(), bad_req),
        Err(PublishError::CeilingAboveOwner)
    );

    let ok_req = PublishRequest {
        scope,
        subscribe: false,
        duration: Duration::Standing,
        discovery: DiscoveryMode::Listed,
        ceiling: ClassLevel(2),
        owner_ceiling: ClassLevel(2),
        title: "Public Doc".to_owned(),
        description: "Summary".to_owned(),
        now: 100,
    };
    let rec = pubs.publish(&mut grants, share.clone(), ok_req).unwrap();
    assert!(rec.may_emit(ClassLevel(1)));
    assert!(!rec.may_emit(ClassLevel(3)));

    assert!(pubs.resolve(&share, &grants, 150).is_some());
    assert_eq!(pubs.listing(&grants, 150).len(), 1);
    assert_eq!(pubs.audit().count(), 1);

    assert!(pubs.unpublish(&mut grants, &share, 200));
    assert!(pubs.resolve(&share, &grants, 201).is_none());
    assert!(pubs.listing(&grants, 201).is_empty());
    assert!(pubs.purge(&share));
}
