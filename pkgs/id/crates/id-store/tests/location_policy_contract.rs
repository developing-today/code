#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::location_policy::ScopeAuthorization;

#[test]
fn scope_authorization_defaults_and_builders() {
    let anon = ScopeAuthorization::anonymous();
    assert_eq!(anon.namespace_id(), "");
    assert_eq!(anon.tenant_scope(), "");
    assert!(!anon.public_visible());
    assert!(!anon.unverified_visible());

    let scoped = ScopeAuthorization::for_scope("ns-alpha", "tenant-1")
        .unwrap()
        .with_public_visible(true)
        .with_unverified_visible(false);
    assert_eq!(scoped.namespace_id(), "ns-alpha");
    assert_eq!(scoped.tenant_scope(), "tenant-1");
    assert!(scoped.public_visible());
    assert!(!scoped.unverified_visible());
}

#[test]
fn scope_authorization_rejects_empty_labels() {
    assert!(ScopeAuthorization::for_scope("", "tenant-1").is_err());
    assert!(ScopeAuthorization::for_scope("ns-alpha", "").is_err());
}
