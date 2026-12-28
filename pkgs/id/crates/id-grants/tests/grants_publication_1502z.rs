//! Integration tests for `id_grants::publication` public-share identifier
//! parsing, atomic publish/unpublish lifecycle, ceiling checks, and audit trail
//! (`Refs #5802`, `#14781`).

use std::collections::BTreeMap;

use id_grants::publication::{
    ClassLevel, DiscoveryMode, PublishError, PublishRequest, Publications, ShareId,
    UNLISTED_LABEL, UNPUBLISH_NOTICE,
};
use id_grants::{Duration, GrantSet, Scope};

fn sample_request(now: u64, scope_level: u8, ceiling: u8, owner_ceiling: u8) -> PublishRequest {
    let mut scope = BTreeMap::new();
    scope.insert(Scope::Object("doc-001".to_owned()), ClassLevel(scope_level));
    PublishRequest {
        scope,
        subscribe: false,
        duration: Duration::Standing,
        discovery: DiscoveryMode::default(),
        ceiling: ClassLevel(ceiling),
        owner_ceiling: ClassLevel(owner_ceiling),
        title: "Public Architecture Note".to_owned(),
        description: "Read-only share for review".to_owned(),
        now,
    }
}

#[test]
fn share_id_mint_and_parse_enforce_canonical_lowercase_hex() {
    assert!(!UNPUBLISH_NOTICE.is_empty());
    assert_eq!(UNLISTED_LABEL, "anyone with the link");

    let minted = ShareId::mint([0xab_u8; 32]);
    assert_eq!(minted.as_str().len(), 64);
    assert_eq!(ShareId::parse(minted.as_str()), Some(minted.clone()));
    assert_eq!(ShareId::parse(&minted.as_str().to_uppercase()), None);
    assert_eq!(ShareId::parse("short"), None);
}

#[test]
fn publish_resolve_unpublish_and_ceiling_refusals_are_atomic() -> Result<(), PublishError> {
    let mut grants = GrantSet::new();
    let mut pubs = Publications::new("owner-alice");

    // Empty scope is rejected.
    let mut empty_req = sample_request(1_000, 1, 2, 2);
    empty_req.scope.clear();
    assert_eq!(
        pubs.publish(&mut grants, ShareId::mint([0x01; 32]), empty_req),
        Err(PublishError::EmptyScope)
    );

    // Ceiling above owner ceiling is rejected.
    assert_eq!(
        pubs.publish(
            &mut grants,
            ShareId::mint([0x02; 32]),
            sample_request(1_000, 1, 3, 2)
        ),
        Err(PublishError::CeilingAboveOwner)
    );

    // Scope classified above share ceiling is rejected.
    assert_eq!(
        pubs.publish(
            &mut grants,
            ShareId::mint([0x03; 32]),
            sample_request(1_000, 3, 2, 3)
        ),
        Err(PublishError::AboveCeiling(Scope::Object(
            "doc-001".to_owned()
        )))
    );

    // Valid publish succeeds and resolves to a manifest.
    let share = ShareId::mint([0x10; 32]);
    let _record = pubs.publish(&mut grants, share.clone(), sample_request(1_000, 1, 2, 2))?;
    assert!(pubs.resolve(&share, &grants, 1_005).is_some());
    assert_eq!(pubs.audit().count(), 1);

    // Reusing the same ShareId is refused even after unpublish.
    assert!(pubs.unpublish(&mut grants, &share, 1_010));
    assert!(pubs.resolve(&share, &grants, 1_015).is_none());
    assert_eq!(
        pubs.publish(&mut grants, share, sample_request(1_020, 1, 2, 2)),
        Err(PublishError::IdentifierUsed)
    );
    Ok(())
}
