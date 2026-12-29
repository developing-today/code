#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_grants::{
    ClassLevel, DiscoveryMode, Duration, GrantSet, Operation, Publications, PublishError,
    PublishRequest, Scope, ShareId, UNLISTED_LABEL, UNPUBLISH_NOTICE,
};

fn sample_request(
    scope: BTreeMap<Scope, ClassLevel>,
    discovery: DiscoveryMode,
    ceiling: ClassLevel,
    owner_ceiling: ClassLevel,
) -> PublishRequest {
    PublishRequest {
        scope,
        subscribe: true,
        duration: Duration::Standing,
        discovery,
        ceiling,
        owner_ceiling,
        title: "Cloud Status Feed".to_owned(),
        description: "Public read-only snapshot".to_owned(),
        now: 1_700_000_000,
    }
}

#[test]
fn share_id_mint_parse_and_serde_validation() {
    let share = ShareId::mint([0xab; 32]);
    assert_eq!(share.as_str().len(), 64);
    assert_eq!(ShareId::parse(share.as_str()), Some(share.clone()));
    assert_eq!(ShareId::parse(&share.as_str().to_uppercase()), None);
    assert_eq!(ShareId::parse("too-short"), None);

    let json = serde_json::to_string(&share).expect("serializes");
    let decoded: ShareId = serde_json::from_str(&json).expect("deserializes");
    assert_eq!(decoded, share);
    assert!(serde_json::from_str::<ShareId>("\"not-hex\"").is_err());

    assert!(!UNPUBLISH_NOTICE.is_empty());
    assert_eq!(UNLISTED_LABEL, "anyone with the link");
}

#[test]
fn publish_rejects_empty_scope_and_classification_ceiling_violations_atomically() {
    let mut grants = GrantSet::new();
    let mut book = Publications::new("owner-1");
    let share = ShareId::mint([0x11; 32]);

    assert_eq!(
        book.publish(
            &mut grants,
            share.clone(),
            sample_request(
                BTreeMap::new(),
                DiscoveryMode::Listed,
                ClassLevel(1),
                ClassLevel(2)
            ),
        ),
        Err(PublishError::EmptyScope)
    );

    let mut scope = BTreeMap::new();
    scope.insert(Scope::Object("doc-1".to_owned()), ClassLevel(1));
    assert_eq!(
        book.publish(
            &mut grants,
            share.clone(),
            sample_request(
                scope.clone(),
                DiscoveryMode::Listed,
                ClassLevel(3),
                ClassLevel(2)
            ),
        ),
        Err(PublishError::CeilingAboveOwner)
    );

    scope.insert(Scope::Object("secret-doc".to_owned()), ClassLevel(4));
    assert_eq!(
        book.publish(
            &mut grants,
            share.clone(),
            sample_request(scope, DiscoveryMode::Listed, ClassLevel(2), ClassLevel(4)),
        ),
        Err(PublishError::AboveCeiling(Scope::Object(
            "secret-doc".to_owned()
        )))
    );

    assert_eq!(book.audit().count(), 0);
    assert!(book.resolve(&share, &grants, 1_700_000_000).is_none());
}

#[test]
fn publish_resolve_listing_unpublish_and_purge_prevent_share_id_reuse() {
    let mut grants = GrantSet::new();
    let mut book = Publications::new("owner-2");
    let listed_share = ShareId::mint([0x22; 32]);
    let unlisted_share = ShareId::mint([0x33; 32]);

    let mut scope = BTreeMap::new();
    scope.insert(Scope::Collection("col-status".to_owned()), ClassLevel(1));

    let record = book
        .publish(
            &mut grants,
            listed_share.clone(),
            sample_request(
                scope.clone(),
                DiscoveryMode::Listed,
                ClassLevel(2),
                ClassLevel(3),
            ),
        )
        .expect("publishes listed");
    assert!(record.may_emit(ClassLevel(2)));
    assert!(!record.may_emit(ClassLevel(3)));
    assert!(record.operations.contains(&Operation::Read));
    assert!(record.operations.contains(&Operation::Subscribe));

    book.publish(
        &mut grants,
        unlisted_share.clone(),
        sample_request(
            scope.clone(),
            DiscoveryMode::Unlisted,
            ClassLevel(2),
            ClassLevel(3),
        ),
    )
    .expect("publishes unlisted");

    let manifest = book
        .resolve(&listed_share, &grants, 1_700_000_010)
        .expect("resolves listed");
    assert_eq!(manifest.owner, "owner-2");
    assert_eq!(manifest.discovery, DiscoveryMode::Listed);

    let listing = book.listing(&grants, 1_700_000_010);
    assert_eq!(listing.len(), 1);
    assert_eq!(listing[0].share, listed_share);

    assert!(book.unpublish(&mut grants, &listed_share, 1_700_000_020));
    assert!(!book.unpublish(&mut grants, &listed_share, 1_700_000_021));
    assert!(
        book.resolve(&listed_share, &grants, 1_700_000_025)
            .is_none()
    );
    assert!(book.listing(&grants, 1_700_000_025).is_empty());

    assert!(book.purge(&listed_share));
    assert!(!book.purge(&listed_share));

    assert_eq!(
        book.publish(
            &mut grants,
            listed_share,
            sample_request(scope, DiscoveryMode::Listed, ClassLevel(2), ClassLevel(3)),
        ),
        Err(PublishError::IdentifierUsed)
    );
}
