//! Publication, `ShareId` validation, and `GrantSetSnapshot` persistence
//! regression tests for `id_grants`.

use std::collections::{BTreeMap, BTreeSet};

use id_grants::{
    AccessRequest, ClassLevel, Decision, Delegation, DiscoveryMode, Duration, Grant, GrantId,
    GrantSet, GrantSetSnapshot, Operation, Publications, PublishRequest, Requester,
    SNAPSHOT_FORMAT, Scope, ShareId, Subject, UNLISTED_LABEL, UNPUBLISH_NOTICE,
};

fn build_root_grant(id: &str, subject: Subject, duration: Duration) -> Grant {
    let mut scopes = BTreeSet::new();
    scopes.insert(Scope::Object(String::from("doc:alpha")));

    let mut operations = BTreeSet::new();
    operations.insert(Operation::Read);

    Grant {
        id: GrantId(String::from(id)),
        issuer: String::from("owner:alice"),
        subject,
        scopes,
        operations,
        duration,
        delegation: Delegation {
            may_delegate: false,
            may_redelegate: false,
        },
        parent: None,
    }
}

#[test]
fn share_id_mint_parse_and_serde_enforce_strict_lowercase_hex() {
    let minted = ShareId::mint([0xab; 32]);
    assert_eq!(minted.as_str().len(), 64);
    assert_eq!(minted.as_str(), "ab".repeat(32));
    assert_eq!(ShareId::parse(minted.as_str()), Some(minted.clone()));

    let upper = "AB".repeat(32);
    assert_eq!(ShareId::parse(&upper), None);
    assert_eq!(ShareId::parse("short"), None);
    assert_eq!(ShareId::parse(&"zz".repeat(32)), None);

    let serialized = serde_json::to_string(&minted);
    assert!(serialized.is_ok());
    let json = serialized.unwrap_or_default();
    let roundtrip: Result<ShareId, _> = serde_json::from_str(&json);
    assert_eq!(roundtrip.ok(), Some(minted));

    let bad_json = format!("\"{upper}\"");
    let rejected: Result<ShareId, _> = serde_json::from_str(&bad_json);
    assert!(rejected.is_err());
}

#[test]
fn discovery_defaults_and_publication_lifecycle_enforce_unpublish_and_listing() {
    assert_eq!(DiscoveryMode::default(), DiscoveryMode::Unlisted);
    assert!(!UNLISTED_LABEL.is_empty());
    assert!(!UNPUBLISH_NOTICE.is_empty());
    assert_eq!(Operation::Read.name(), "read");
    assert_eq!(Operation::Subscribe.name(), "subscribe");
    assert_eq!(Operation::Write.name(), "write");
    assert_eq!(Operation::Append.name(), "append");

    let mut grants = GrantSet::new();
    let mut pubs = Publications::new("owner:alice");

    let mut scope = BTreeMap::new();
    scope.insert(Scope::Object(String::from("doc:public-1")), ClassLevel(1));

    let share_listed = ShareId::mint([0x11; 32]);
    let req_listed = PublishRequest {
        scope: scope.clone(),
        subscribe: false,
        duration: Duration::Standing,
        discovery: DiscoveryMode::Listed,
        ceiling: ClassLevel(2),
        owner_ceiling: ClassLevel(3),
        title: String::from("Public Guide"),
        description: String::from("Listed reference"),
        now: 100,
    };
    let pub_res = pubs.publish(&mut grants, share_listed.clone(), req_listed);
    assert!(pub_res.is_ok());

    let share_unlisted = ShareId::mint([0x22; 32]);
    let req_unlisted = PublishRequest {
        scope,
        subscribe: true,
        duration: Duration::ExpiresAt(500),
        discovery: DiscoveryMode::Unlisted,
        ceiling: ClassLevel(2),
        owner_ceiling: ClassLevel(3),
        title: String::from("Link Only"),
        description: String::from("Unlisted reference"),
        now: 100,
    };
    assert!(
        pubs.publish(&mut grants, share_unlisted.clone(), req_unlisted)
            .is_ok()
    );

    let listing = pubs.listing(&grants, 200);
    assert_eq!(listing.len(), 1);
    assert_eq!(listing[0].share, share_listed);

    assert!(pubs.resolve(&share_unlisted, &grants, 200).is_some());
    assert!(pubs.resolve(&share_unlisted, &grants, 600).is_none());

    assert!(pubs.unpublish(&mut grants, &share_listed, 250));
    assert!(pubs.resolve(&share_listed, &grants, 250).is_none());
    assert!(pubs.listing(&grants, 250).is_empty());
    assert_eq!(pubs.audit().count(), 2);

    assert!(pubs.purge(&share_listed));
    assert_eq!(pubs.audit().count(), 1);
}

#[test]
fn grant_set_snapshot_roundtrip_preserves_revocation_and_authorization() {
    let mut set = GrantSet::new();
    let standing = build_root_grant(
        "grant:standing",
        Subject::Identity(String::from("user:bob")),
        Duration::Standing,
    );
    let revocable = build_root_grant(
        "grant:revoked",
        Subject::Identity(String::from("user:carol")),
        Duration::ExpiresAt(1_000),
    );
    assert!(set.insert_root(standing).is_ok());
    assert!(set.insert_root(revocable).is_ok());
    assert!(set.revoke(&GrantId(String::from("grant:revoked"))));

    let snap = set.to_snapshot();
    assert_eq!(snap.format, SNAPSHOT_FORMAT);
    assert!(snap.is_supported_format());
    assert!(!snap.is_empty());
    assert_eq!(snap.grant_count(), 2);
    assert_eq!(snap.root_count(), 2);
    assert_eq!(snap.delegated_count(), 0);
    assert_eq!(snap.revoked_count(), 1);
    assert_eq!(snap.consumed_count(), 0);

    let json = serde_json::to_string(&snap);
    assert!(json.is_ok());
    let decoded: Result<GrantSetSnapshot, _> = serde_json::from_str(&json.unwrap_or_default());
    assert!(decoded.is_ok());

    let restored = decoded.ok().and_then(|s| GrantSet::from_snapshot(s).ok());
    assert!(restored.is_some());
    if let Some(restored_set) = restored {
        assert_eq!(restored_set.len(), 2);
        assert_eq!(restored_set.revoked_count(), 1);
        assert_eq!(restored_set.live_count(500), 1);

        let bob = Requester {
            identity: String::from("user:bob"),
            groups: BTreeSet::new(),
        };
        let req = AccessRequest {
            requester: Some(&bob),
            object: "doc:alpha",
            collection: None,
            operation: Operation::Read,
            now: 500,
        };
        assert!(matches!(
            restored_set.authorize_rooted_in(&req, "owner:alice"),
            Decision::Allow { .. }
        ));
    }

    let mut unsupported = snap;
    unsupported.format = SNAPSHOT_FORMAT + 99;
    assert!(!unsupported.is_supported_format());
    assert!(GrantSet::from_snapshot(unsupported).is_err());
}
