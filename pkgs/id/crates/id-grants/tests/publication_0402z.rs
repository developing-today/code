//! Integration contract tests for `id_grants::publication` (#14781).
//!
//! Exercises `ShareId::mint`/`parse`, atomic `Publications::publish`,
//! `unpublish`, `resolve`, `listing`, `audit`, `purge`, classification
//! ceiling checks, and identifier non-reuse invariants.

use std::collections::BTreeMap;

use id_grants::{
    ClassLevel, DiscoveryMode, Duration, GrantSet, Operation, Publications, PublishError,
    PublishRequest, Scope, ShareId, UNLISTED_LABEL, UNPUBLISH_NOTICE,
};

fn base_request(discovery: DiscoveryMode, subscribe: bool, duration: Duration) -> PublishRequest {
    PublishRequest {
        scope: BTreeMap::from([(Scope::Object(String::from("doc-0402z")), ClassLevel(1))]),
        subscribe,
        duration,
        discovery,
        ceiling: ClassLevel(2),
        owner_ceiling: ClassLevel(3),
        title: String::from("Public Notes"),
        description: String::from("Read-only public share"),
        now: 1_000,
    }
}

#[test]
fn share_id_mint_and_parse_enforce_64_lowercase_hex_characters() {
    let share = ShareId::mint([0xab_u8; 32]);
    assert_eq!(share.as_str().len(), 64);
    assert_eq!(ShareId::parse(share.as_str()), Some(share.clone()));

    assert_eq!(ShareId::parse("short"), None);
    assert_eq!(ShareId::parse(&share.as_str().to_uppercase()), None);
    let mut bad_char = String::from(&share.as_str()[..63]);
    bad_char.push('g');
    assert_eq!(ShareId::parse(&bad_char), None);

    assert!(!UNPUBLISH_NOTICE.is_empty());
    assert_eq!(UNLISTED_LABEL, "anyone with the link");
}

#[test]
fn publish_resolve_listing_unpublish_and_purge_maintain_non_reuse() {
    let mut grants = GrantSet::new();
    let mut books = Publications::new("owner:alice");

    let listed_id = ShareId::mint([1_u8; 32]);
    let unlisted_id = ShareId::mint([2_u8; 32]);

    let listed_rec = books.publish(
        &mut grants,
        listed_id.clone(),
        base_request(DiscoveryMode::Listed, true, Duration::ExpiresAt(2_000)),
    );
    assert!(listed_rec.is_ok());
    if let Ok(rec) = listed_rec {
        assert!(rec.may_emit(ClassLevel(2)));
        assert!(!rec.may_emit(ClassLevel(3)));
        assert!(rec.operations.contains(&Operation::Read));
        assert!(rec.operations.contains(&Operation::Subscribe));
        assert!(!rec.operations.contains(&Operation::Write));
    }

    let unlisted_rec = books.publish(
        &mut grants,
        unlisted_id.clone(),
        base_request(DiscoveryMode::Unlisted, false, Duration::Standing),
    );
    assert!(unlisted_rec.is_ok());

    let resolved = books.resolve(&listed_id, &grants, 1_500);
    assert!(resolved.is_some());
    if let Some(manifest) = resolved {
        assert_eq!(manifest.owner, "owner:alice");
        assert_eq!(manifest.discovery, DiscoveryMode::Listed);
        assert_eq!(manifest.title, "Public Notes");
    }

    let listed_now = books.listing(&grants, 1_500);
    assert_eq!(listed_now.len(), 1);
    assert_eq!(listed_now[0].share, listed_id);

    // After expiry (2_001 > 2_000), listed share stops resolving and drops from listing.
    assert_eq!(books.resolve(&listed_id, &grants, 2_001), None);
    assert!(books.listing(&grants, 2_001).is_empty());

    // Unpublish retires the record and revokes the grant; unpublishing twice returns false.
    assert!(books.unpublish(&mut grants, &unlisted_id, 1_600));
    assert!(!books.unpublish(&mut grants, &unlisted_id, 1_601));
    assert_eq!(books.resolve(&unlisted_id, &grants, 1_600), None);
    assert_eq!(books.audit().count(), 2);

    // Purging drops the retired audit entry but never allows reusing the ShareId.
    assert!(books.purge(&unlisted_id));
    assert!(!books.purge(&unlisted_id));
    assert_eq!(books.audit().count(), 1);

    assert_eq!(
        books.publish(
            &mut grants,
            unlisted_id,
            base_request(DiscoveryMode::Unlisted, false, Duration::Standing),
        ),
        Err(PublishError::IdentifierUsed)
    );
}

#[test]
fn publish_refuses_empty_scope_and_classification_ceiling_violations_atomically() {
    let mut grants = GrantSet::new();
    let mut books = Publications::new("owner:bob");

    let mut empty_req = base_request(DiscoveryMode::Unlisted, false, Duration::Standing);
    empty_req.scope.clear();
    assert_eq!(
        books.publish(&mut grants, ShareId::mint([3_u8; 32]), empty_req),
        Err(PublishError::EmptyScope)
    );

    let mut above_owner = base_request(DiscoveryMode::Unlisted, false, Duration::Standing);
    above_owner.ceiling = ClassLevel(4);
    above_owner.owner_ceiling = ClassLevel(3);
    assert_eq!(
        books.publish(&mut grants, ShareId::mint([4_u8; 32]), above_owner),
        Err(PublishError::CeilingAboveOwner)
    );

    let secret_obj = Scope::Object(String::from("secret-doc"));
    let mut above_share = base_request(DiscoveryMode::Unlisted, false, Duration::Standing);
    above_share.scope.insert(secret_obj.clone(), ClassLevel(5));
    assert_eq!(
        books.publish(&mut grants, ShareId::mint([5_u8; 32]), above_share),
        Err(PublishError::AboveCeiling(secret_obj))
    );

    assert_eq!(books.audit().count(), 0);
}
