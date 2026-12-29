//! Integration tests for `id_grants::publication` public share lifecycle, ceilings, and discovery.
//!
//! Refs #5802, #14781, #14782.

use std::collections::BTreeMap;

use id_grants::{
    AccessRequest, ClassLevel, Decision, DiscoveryMode, Duration, GrantSet, Operation,
    Publications, PublishError, PublishRequest, Scope, ShareId, UNLISTED_LABEL, UNPUBLISH_NOTICE,
};

fn base_request(discovery: DiscoveryMode, title: &str) -> PublishRequest {
    PublishRequest {
        scope: BTreeMap::from([(Scope::Object("note-1".to_owned()), ClassLevel(1))]),
        subscribe: true,
        duration: Duration::Standing,
        discovery,
        ceiling: ClassLevel(2),
        owner_ceiling: ClassLevel(3),
        title: title.to_owned(),
        description: "Public summary".to_owned(),
        now: 1_000,
    }
}

#[test]
fn share_id_mint_and_parse_enforce_strict_lowercase_hex() {
    let minted = ShareId::mint([0xab; 32]);
    assert_eq!(minted.as_str().len(), 64);
    assert_eq!(ShareId::parse(minted.as_str()), Some(minted.clone()));

    // Uppercase, short, and non-hex strings must be rejected.
    assert_eq!(ShareId::parse(&minted.as_str().to_ascii_uppercase()), None);
    assert_eq!(ShareId::parse("abcd"), None);
    let mut bad_char = "a".repeat(63);
    bad_char.push('g');
    assert_eq!(ShareId::parse(&bad_char), None);

    assert!(!UNPUBLISH_NOTICE.is_empty());
    assert_eq!(UNLISTED_LABEL, "anyone with the link");
}

#[test]
fn publish_unpublish_purge_and_listing_enforce_atomicity_and_non_reuse() {
    let mut grants = GrantSet::new();
    let mut pubs = Publications::new("owner-alice");

    let listed_id = ShareId::mint([0x11; 32]);
    let unlisted_id = ShareId::mint([0x22; 32]);
    let never_id = ShareId::mint([0x33; 32]);

    let pub_listed = pubs.publish(
        &mut grants,
        listed_id.clone(),
        base_request(DiscoveryMode::Listed, "Public Notes"),
    );
    assert!(pub_listed.is_ok());
    if let Ok(rec) = pub_listed {
        assert!(rec.may_emit(ClassLevel(2)));
        assert!(!rec.may_emit(ClassLevel(3)));
        assert!(rec.operations.contains(&Operation::Read));
        assert!(rec.operations.contains(&Operation::Subscribe));
    }

    assert!(
        pubs.publish(
            &mut grants,
            unlisted_id.clone(),
            base_request(DiscoveryMode::Unlisted, "Direct Link Only"),
        )
        .is_ok()
    );

    // Anonymous requester is authorized via the public grant.
    let anon_read = AccessRequest {
        requester: None,
        object: "note-1",
        collection: None,
        operation: Operation::Read,
        now: 1_050,
    };
    assert!(matches!(grants.authorize(&anon_read), Decision::Allow(_)));

    // Both listed and unlisted shares resolve by ShareId; only Listed appears in listing().
    assert!(pubs.resolve(&listed_id, &grants, 1_050).is_some());
    assert!(pubs.resolve(&unlisted_id, &grants, 1_050).is_some());
    assert_eq!(pubs.resolve(&never_id, &grants, 1_050), None);

    let listing = pubs.listing(&grants, 1_050);
    assert_eq!(listing.len(), 1);
    assert_eq!(listing[0].share, listed_id);
    assert_eq!(listing[0].title, "Public Notes");

    // Unpublish revokes grant, hides from resolve & listing, retains in private audit.
    assert!(pubs.unpublish(&mut grants, &listed_id, 1_100));
    assert!(!pubs.unpublish(&mut grants, &listed_id, 1_101));
    assert_eq!(pubs.resolve(&listed_id, &grants, 1_105), None);
    assert!(pubs.listing(&grants, 1_105).is_empty());
    assert_eq!(pubs.audit().count(), 2);

    // Purging retired record drops it from audit but keeps ShareId permanently burned.
    assert!(pubs.purge(&listed_id));
    assert!(!pubs.purge(&listed_id));
    assert_eq!(pubs.audit().count(), 1);

    let reuse = pubs.publish(
        &mut grants,
        listed_id,
        base_request(DiscoveryMode::Listed, "Reused Id"),
    );
    assert_eq!(reuse, Err(PublishError::IdentifierUsed));
}

#[test]
fn publish_refuses_empty_scope_and_classification_ceiling_violations_without_mutating_grants() {
    let mut grants = GrantSet::new();
    let mut pubs = Publications::new("owner-bob");

    let mut empty_req = base_request(DiscoveryMode::Unlisted, "Empty");
    empty_req.scope.clear();
    assert_eq!(
        pubs.publish(&mut grants, ShareId::mint([0x41; 32]), empty_req),
        Err(PublishError::EmptyScope)
    );
    assert!(grants.is_empty());

    let mut above_owner = base_request(DiscoveryMode::Unlisted, "Too High");
    above_owner.ceiling = ClassLevel(5);
    above_owner.owner_ceiling = ClassLevel(3);
    assert_eq!(
        pubs.publish(&mut grants, ShareId::mint([0x42; 32]), above_owner),
        Err(PublishError::CeilingAboveOwner)
    );
    assert!(grants.is_empty());

    let secret_scope = Scope::Object("secret-doc".to_owned());
    let mut item_too_high = base_request(DiscoveryMode::Unlisted, "Secret Leak");
    item_too_high
        .scope
        .insert(secret_scope.clone(), ClassLevel(4));
    assert_eq!(
        pubs.publish(&mut grants, ShareId::mint([0x43; 32]), item_too_high),
        Err(PublishError::AboveCeiling(secret_scope))
    );
    assert!(grants.is_empty());
}
