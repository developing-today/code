//! Contract tests for `id_grants::publication`: canonical `ShareId`
//! minting/parsing, atomic publish validation, classification ceilings,
//! expiry-aware `resolve`/`listing`, and `unpublish`/`purge` dead-link
//! guarantees (`#5802`, `#14781`, `#14790`, `#5799`).

use std::collections::{BTreeMap, BTreeSet};

use id_grants::{
    ClassLevel, DiscoveryMode, Duration, GrantSet, ListingEntry, Operation, Publications,
    PublishError, PublishRequest, Scope, ShareId, UNLISTED_LABEL, UNPUBLISH_NOTICE,
};

fn base_request(discovery: DiscoveryMode, duration: Duration) -> PublishRequest {
    PublishRequest {
        scope: BTreeMap::from([(Scope::Object("doc-1829z".to_owned()), ClassLevel(1))]),
        subscribe: true,
        duration,
        discovery,
        ceiling: ClassLevel(2),
        owner_ceiling: ClassLevel(3),
        title: "Public Spec".to_owned(),
        description: "Core framework spec".to_owned(),
        now: 1_900_000_000,
    }
}

#[test]
fn share_id_mint_parse_and_serde_enforce_canonical_64_lowercase_hex() -> Result<(), String> {
    assert!(!UNPUBLISH_NOTICE.is_empty());
    assert_eq!(UNLISTED_LABEL, "anyone with the link");

    let minted = ShareId::mint([0x0a; 32]);
    assert_eq!(minted.as_str().len(), 64);
    assert_eq!(ShareId::parse(minted.as_str()), Some(minted.clone()));

    let encoded =
        serde_json::to_string(&minted).map_err(|err| format!("serialize ShareId failed: {err}"))?;
    let decoded: ShareId = serde_json::from_str(&encoded)
        .map_err(|err| format!("deserialize ShareId failed: {err}"))?;
    assert_eq!(decoded, minted);

    let short = "a".repeat(63);
    let long = "a".repeat(65);
    let upper = minted.as_str().to_uppercase();
    let non_hex = format!("{}g", "a".repeat(63));
    let padded = format!(" {}", &minted.as_str()[1..]);
    for bad in [
        "",
        short.as_str(),
        long.as_str(),
        upper.as_str(),
        non_hex.as_str(),
        padded.as_str(),
    ] {
        assert_eq!(ShareId::parse(bad), None, "expected None for {bad:?}");
    }
    Ok(())
}

#[test]
fn publish_validation_errors_leave_grants_and_audit_untouched() -> Result<(), PublishError> {
    let mut grants = GrantSet::new();
    let mut book = Publications::new("owner-core");

    let mut empty_req = base_request(DiscoveryMode::Listed, Duration::Standing);
    empty_req.scope.clear();
    assert_eq!(
        book.publish(&mut grants, ShareId::mint([1; 32]), empty_req),
        Err(PublishError::EmptyScope)
    );

    let mut high_ceiling = base_request(DiscoveryMode::Listed, Duration::Standing);
    high_ceiling.ceiling = ClassLevel(4);
    high_ceiling.owner_ceiling = ClassLevel(3);
    assert_eq!(
        book.publish(&mut grants, ShareId::mint([2; 32]), high_ceiling),
        Err(PublishError::CeilingAboveOwner)
    );

    let mut sensitive_item = base_request(DiscoveryMode::Listed, Duration::Standing);
    let secret_scope = Scope::Collection("col-secret".to_owned());
    sensitive_item
        .scope
        .insert(secret_scope.clone(), ClassLevel(3));
    sensitive_item.ceiling = ClassLevel(2);
    assert_eq!(
        book.publish(&mut grants, ShareId::mint([3; 32]), sensitive_item),
        Err(PublishError::AboveCeiling(secret_scope))
    );

    // None of the failed attempts inserted a record into audit.
    assert_eq!(book.audit().count(), 0);

    // A valid publish succeeds and records both Read and Subscribe when subscribe=true.
    let share = ShareId::mint([4; 32]);
    let record = book.publish(
        &mut grants,
        share.clone(),
        base_request(DiscoveryMode::Listed, Duration::Standing),
    )?;
    assert!(record.may_emit(ClassLevel(2)));
    assert!(!record.may_emit(ClassLevel(3)));
    assert_eq!(
        record.operations,
        BTreeSet::from([Operation::Read, Operation::Subscribe])
    );

    // Reusing a live share identifier is rejected with IdentifierUsed.
    assert_eq!(
        book.publish(
            &mut grants,
            share,
            base_request(DiscoveryMode::Listed, Duration::Standing),
        ),
        Err(PublishError::IdentifierUsed)
    );
    Ok(())
}

#[test]
fn resolve_and_listing_respect_discovery_mode_and_expiry_boundary() -> Result<(), PublishError> {
    let mut grants = GrantSet::new();
    let mut book = Publications::new("owner-core");

    let listed_share = ShareId::mint([0x10; 32]);
    let unlisted_share = ShareId::mint([0x20; 32]);
    let expiry = 1_900_000_500_u64;

    let _listed = book.publish(
        &mut grants,
        listed_share.clone(),
        base_request(DiscoveryMode::Listed, Duration::ExpiresAt(expiry)),
    )?;
    let _unlisted = book.publish(
        &mut grants,
        unlisted_share.clone(),
        base_request(DiscoveryMode::Unlisted, Duration::Standing),
    )?;

    // At expiry (inclusive), both resolve, and only the listed share appears in listing.
    let manifest = book.resolve(&listed_share, &grants, expiry);
    assert!(manifest.is_some());
    assert!(book.resolve(&unlisted_share, &grants, expiry).is_some());
    assert_eq!(
        book.listing(&grants, expiry),
        vec![ListingEntry {
            share: listed_share.clone(),
            title: "Public Spec".to_owned(),
            description: "Core framework spec".to_owned(),
        }]
    );

    // One second past expiry, the listed share drops from resolve and listing.
    assert_eq!(book.resolve(&listed_share, &grants, expiry + 1), None);
    assert!(book.listing(&grants, expiry + 1).is_empty());
    Ok(())
}

#[test]
fn unpublish_and_purge_keep_dead_links_permanently_unreusable() -> Result<(), PublishError> {
    let mut grants = GrantSet::new();
    let mut book = Publications::new("owner-core");
    let share = ShareId::mint([0x99; 32]);

    let _rec = book.publish(
        &mut grants,
        share.clone(),
        base_request(DiscoveryMode::Listed, Duration::Standing),
    )?;
    assert!(!book.purge(&share));
    assert!(book.unpublish(&mut grants, &share, 1_900_000_999));
    assert!(!book.unpublish(&mut grants, &share, 1_900_001_000));

    // Unpublished share no longer resolves or lists, but remains in private audit.
    assert_eq!(book.resolve(&share, &grants, 1_900_001_000), None);
    assert!(book.listing(&grants, 1_900_001_000).is_empty());
    let retired: Vec<_> = book.audit().collect();
    assert_eq!(retired.len(), 1);
    assert_eq!(retired[0].unpublished_at, Some(1_900_000_999));

    // Purging drops the retired audit record, yet the ShareId remains permanently used.
    assert!(book.purge(&share));
    assert!(!book.purge(&share));
    assert_eq!(book.audit().count(), 0);
    assert_eq!(
        book.publish(
            &mut grants,
            share,
            base_request(DiscoveryMode::Listed, Duration::Standing),
        ),
        Err(PublishError::IdentifierUsed)
    );
    Ok(())
}
