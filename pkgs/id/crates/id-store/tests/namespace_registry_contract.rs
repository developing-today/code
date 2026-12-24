#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::namespace_registry::{
    AdminScopeAuthorizer, LEGACY_STATE_VERSION, MAX_CONTEXT_LEN, MutationContext, MutationKind,
    STATE_VERSION,
};

#[test]
fn mutation_kind_tokens_context_validation_and_admin_scope() {
    assert!(STATE_VERSION >= LEGACY_STATE_VERSION);
    assert!(MAX_CONTEXT_LEN >= 64);

    for kind in [
        MutationKind::Create,
        MutationKind::Update,
        MutationKind::Revoke,
        MutationKind::Lease,
        MutationKind::Renew,
    ] {
        assert_eq!(MutationKind::from_token(kind.token()), Ok(kind));
    }
    assert!(MutationKind::from_token("invalid-token").is_err());

    let ctx = MutationContext::new("alice", "tenant-a", "req-001").unwrap();
    assert_eq!(ctx.tenant_scope(), "tenant-a");
    assert!(MutationContext::new("", "tenant-a", "req-001").is_err());

    let auth = AdminScopeAuthorizer::new("admin-scope");
    assert_eq!(auth.admin_scope(), "admin-scope");
}
