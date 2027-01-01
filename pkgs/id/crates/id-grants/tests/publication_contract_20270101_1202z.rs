//! Integration contract tests for `id_grants::publication` (#5802, #14781, #14782, #14790).
//!
//! Strictly additive verification covering `ShareId` canonical hex parsing,
//! `DiscoveryMode` defaults, `PublicationRecord::may_emit`, atomic refusal
//! semantics on `PublishError`, `unpublish`/`audit`/`purge` lifecycle, and
//! permanent identifier retirement.

use std::collections::BTreeMap;

use id_grants::{
    ClassLevel, DiscoveryMode, Duration, GrantSet, Operation, PublicationRecord, Publications,
    PublishError, PublishRequest, Scope, ShareId, UNLISTED_LABEL, UNPUBLISH_NOTICE,
};

fn make_request(scope: BTreeMap<Scope, ClassLevel>, discovery: DiscoveryMode) -> PublishRequest {
    PublishRequest {
        scope,
        subscribe: true,
        duration: Duration::Standing,
        discovery,
        ceiling: ClassLevel(2),
        owner_ceiling: ClassLevel(3),
        title: "Field Notes".to_owned(),
        description: "Public summary".to_owned(),
        now: 1_800_000_000,
    }
}

#[test]
fn share_id_mint_and_parse_enforce_canonical_lowercase_hex() {
    let minted = ShareId::mint([0x0a; 32]);
    assert_eq!(minted.as_str().len(), 64);
    assert_eq!(minted.to_string(), minted.as_str());
    assert_eq!(ShareId::parse(minted.as_str()), Some(minted.clone()));

    let upper = minted.as_str().to_uppercase();
    assert_eq!(ShareId::parse(&upper), None);
    assert_eq!(ShareId::parse(""), None);
    assert_eq!(ShareId::parse(&minted.as_str()[..63]), None);
    assert_eq!(ShareId::parse(&format!("{}a", minted.as_str())), None);
    assert_eq!(
        ShareId::parse(&format!("{} ", &minted.as_str()[..63])),
        None
    );

    let json = serde_json::to_string(&minted).ok();
    assert!(json.is_some());
    if let Some(raw) = json {
        assert_eq!(serde_json::from_str::<ShareId>(&raw).ok(), Some(minted));
    }
}

#[test]
fn constants_discovery_default_and_may_emit_match_contract() {
    assert!(!UNPUBLISH_NOTICE.is_empty());
    assert_eq!(UNLISTED_LABEL, "anyone with the link");
    assert_eq!(DiscoveryMode::default(), DiscoveryMode::Unlisted);

    let mut grants = GrantSet::new();
    let mut book = Publications::new("owner-1");
    let share = ShareId::mint([0x22; 32]);
    let scope = BTreeMap::from([(Scope::Object("doc-a".to_owned()), ClassLevel(1))]);
    let res = book.publish(
        &mut grants,
        share,
        make_request(scope, DiscoveryMode::Unlisted),
    );
    assert!(res.is_ok());
    if let Ok(record) = res {
        let owned: PublicationRecord = record.clone();
        assert!(owned.may_emit(ClassLevel(0)));
        assert!(owned.may_emit(ClassLevel(2)));
        assert!(!owned.may_emit(ClassLevel(3)));
        assert!(owned.operations.contains(&Operation::Read));
        assert!(owned.operations.contains(&Operation::Subscribe));
    }
}

#[test]
fn publish_refusals_leave_book_and_grants_unchanged() {
    let mut grants = GrantSet::new();
    let mut book = Publications::new("owner-1");
    let share = ShareId::mint([0x33; 32]);

    let empty = make_request(BTreeMap::new(), DiscoveryMode::Listed);
    assert_eq!(
        book.publish(&mut grants, share.clone(), empty),
        Err(PublishError::EmptyScope)
    );

    let mut too_high_ceiling = make_request(
        BTreeMap::from([(Scope::Object("doc-1".to_owned()), ClassLevel(0))]),
        DiscoveryMode::Listed,
    );
    too_high_ceiling.ceiling = ClassLevel(5);
    assert_eq!(
        book.publish(&mut grants, share.clone(), too_high_ceiling),
        Err(PublishError::CeilingAboveOwner)
    );

    let item_scope = Scope::Object("secret-doc".to_owned());
    let above_item = make_request(
        BTreeMap::from([(item_scope.clone(), ClassLevel(3))]),
        DiscoveryMode::Listed,
    );
    assert_eq!(
        book.publish(&mut grants, share.clone(), above_item),
        Err(PublishError::AboveCeiling(item_scope))
    );

    assert_eq!(book.audit().count(), 0);
    assert_eq!(book.resolve(&share, &grants, 1_800_000_001), None);
    assert_eq!(book.listing(&grants, 1_800_000_001), Vec::new());
}

#[test]
fn unpublish_audit_and_purge_permanently_retire_share_id() {
    let mut grants = GrantSet::new();
    let mut book = Publications::new("owner-1");
    let listed = ShareId::mint([0x44; 32]);
    let unlisted = ShareId::mint([0x55; 32]);

    let scope = BTreeMap::from([(Scope::Object("note-1".to_owned()), ClassLevel(0))]);
    assert!(
        book.publish(
            &mut grants,
            listed.clone(),
            make_request(scope.clone(), DiscoveryMode::Listed)
        )
        .is_ok()
    );
    assert!(
        book.publish(
            &mut grants,
            unlisted.clone(),
            make_request(scope.clone(), DiscoveryMode::Unlisted)
        )
        .is_ok()
    );

    let entries = book.listing(&grants, 1_800_000_005);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].share, listed);
    assert!(book.resolve(&unlisted, &grants, 1_800_000_005).is_some());

    assert!(book.unpublish(&mut grants, &listed, 1_800_000_010));
    assert!(!book.unpublish(&mut grants, &listed, 1_800_000_011));
    assert_eq!(book.resolve(&listed, &grants, 1_800_000_012), None);
    assert_eq!(book.listing(&grants, 1_800_000_012), Vec::new());
    assert_eq!(book.audit().count(), 2);

    assert!(book.purge(&listed));
    assert!(!book.purge(&listed));
    assert_eq!(book.audit().count(), 1);

    assert_eq!(
        book.publish(
            &mut grants,
            listed,
            make_request(scope, DiscoveryMode::Listed)
        ),
        Err(PublishError::IdentifierUsed)
    );
}
