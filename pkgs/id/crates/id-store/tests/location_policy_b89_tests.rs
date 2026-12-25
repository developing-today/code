#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::TypedLocator;
use id_store::location_index::LocationIndex;
use id_store::location_policy::{AckResult, ExternalAck, ScopeAuthorization};

#[test]
fn scope_authorization_builders_and_validation() {
    let auth = ScopeAuthorization::for_scope("ns-alpha", "tenant-1")
        .unwrap()
        .with_public_visible(true)
        .with_unverified_visible(true);
    assert_eq!(auth.namespace_id(), "ns-alpha");
    assert_eq!(auth.tenant_scope(), "tenant-1");
    assert!(auth.public_visible());
    assert!(auth.unverified_visible());

    assert!(ScopeAuthorization::for_scope("", "tenant-1").is_err());
    assert!(ScopeAuthorization::for_scope("ns-alpha", "").is_err());
}

#[test]
fn anonymous_authorization_defaults_to_private() {
    let anon = ScopeAuthorization::anonymous();
    assert_eq!(anon.namespace_id(), "");
    assert_eq!(anon.tenant_scope(), "");
    assert!(!anon.public_visible());
    assert!(!anon.unverified_visible());
}

#[test]
fn authorized_view_on_empty_index_acknowledges_absent_consistently() {
    let index = LocationIndex::new("ns-alpha", "tenant-1").unwrap();
    let auth = ScopeAuthorization::for_scope("ns-alpha", "tenant-1").unwrap();
    let view = auth.view(&index);

    assert!(view.is_visibly_empty());
    assert_eq!(view.visible_len(), 0);
    assert!(view.projection().is_empty());

    let cid = ContentId::new(HashProfile::RawBlake3_256, [0x44; 32]);
    let loc = TypedLocator::parse_tagged("laptop/local/blobs/44").unwrap();
    assert_eq!(view.candidate_count(&cid), 0);
    assert!(view.candidates(&cid).is_empty());
    assert!(view.entry(&cid, &loc).is_none());
    assert_eq!(view.acknowledge(&cid, &loc), AckResult::NotPresent);
    assert_eq!(
        view.acknowledge_external(&cid, &loc),
        ExternalAck::NotVerifiedPresent
    );
}
