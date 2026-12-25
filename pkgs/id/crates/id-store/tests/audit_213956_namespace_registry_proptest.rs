//! Property-based audit suite for `id_store::namespace_registry`.
//!
//! Run telemetry:
//! - Active runtime model: Gemini (runtime only exposes generic name `Gemini`)
//! - UTC timestamp: 2026-12-24T21:39:56Z
//! - Local timestamp: 2026-12-24T15:39:56-06:00 (America/Chicago)
//! - Target module: `pkgs/id/crates/id-store/src/namespace_registry.rs`
//!
//! Invariants covered:
//! 1. `MutationContext::new` ASCII-graphic and 1..=255 length boundary enforcement.
//! 2. Store-profile immutability on `update` (`StoreProfileChange`) vs. explicit
//!    `revoke` + `create` transition and canonical CBOR round-trip fidelity.
//! 3. Lease grant/expiry/early-renewal (`expires_at + term`, not `now + term`)
//!    and canonical CBOR serialization equivalence.
//! 4. `ResolutionCache` generation-scoped validation, stale invalidation, and
//!    refresh after registry mutations.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_namespace::ServerAuthority;
use id_core::namespace_definition::{
    CoreKind, NamespaceDefinition, NamespaceId, RegistryId, Token,
};
use id_store::namespace_registry::{
    AdminScopeAuthorizer, MAX_CONTEXT_LEN, MutationContext, MutationKind, RegistryState,
    RegistryStateError, ResolutionCache,
};
use proptest::prelude::*;

const ADMIN_SCOPE: &str = "registry-admin";

fn definition_with(
    name: &str,
    core: CoreKind,
    handler: &str,
    schema_version: u64,
    store_profile: &str,
) -> NamespaceDefinition {
    NamespaceDefinition {
        namespace: NamespaceId::new(name).unwrap(),
        core,
        handler: Token::new("handler", handler).unwrap(),
        encoding_profile: Token::new("encoding", "text").unwrap(),
        read_policy: Token::new("read", "anyone").unwrap(),
        write_policy: Token::new("write", "owner").unwrap(),
        shorthand_policy: Token::new("shorthand", "none").unwrap(),
        schema_version,
        store_profile: Token::new("store_profile", store_profile).unwrap(),
    }
}

fn admin_context() -> MutationContext {
    MutationContext::new("operator", "tenant-a", ADMIN_SCOPE).unwrap()
}

fn admin_authorizer() -> AdminScopeAuthorizer {
    AdminScopeAuthorizer::new(ADMIN_SCOPE)
}

fn ns_name_strategy() -> impl Strategy<Value = String> {
    prop::string::string_regex("[a-z][a-z0-9-]{1,12}").unwrap()
}

fn ascii_graphic_token(max_len: usize) -> impl Strategy<Value = String> {
    prop::collection::vec(0x21u8..=0x7eu8, 1..=max_len)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap())
}

proptest! {
    #[test]
    fn mutation_context_accepts_visible_ascii_and_rejects_boundaries(
        principal in ascii_graphic_token(64),
        tenant in ascii_graphic_token(64),
        scope in ascii_graphic_token(64),
        extra in 1usize..=32,
    ) {
        let ctx = MutationContext::new(principal.clone(), tenant.clone(), scope.clone()).unwrap();
        prop_assert_eq!(ctx.principal(), principal.as_str());
        prop_assert_eq!(ctx.tenant_scope(), tenant.as_str());
        prop_assert_eq!(ctx.authorization_scope(), scope.as_str());

        prop_assert!(matches!(
            MutationContext::new("", tenant.clone(), scope.clone()),
            Err(RegistryStateError::InvalidContext { field: "principal", .. })
        ), "expected Err(RegistryStateError::InvalidContext)");
        prop_assert!(matches!(
            MutationContext::new(format!("{principal} "), tenant.clone(), scope.clone()),
            Err(RegistryStateError::InvalidContext { field: "principal", .. })
        ), "expected Err(RegistryStateError::InvalidContext)");

        let oversized = "a".repeat(MAX_CONTEXT_LEN + extra);
        prop_assert!(matches!(
            MutationContext::new(principal, oversized, scope),
            Err(RegistryStateError::InvalidContext { field: "tenant_scope", .. })
        ), "expected Err(RegistryStateError::InvalidContext)");
    }

    #[test]
    fn store_profile_immutability_and_revoke_recreate_roundtrip(
        ns_name in ns_name_strategy(),
        schema_v1 in 1u64..=100,
        schema_v2 in 1u64..=100,
        use_turso_first in any::<bool>(),
    ) {
        let (profile_a, profile_b) = if use_turso_first {
            ("turso-libsql-http", "redb")
        } else {
            ("redb", "turso-libsql-http")
        };

        let mut state = RegistryState::new(RegistryId::server("audit-srv-1").unwrap());
        let auth = admin_authorizer();
        let ctx = admin_context();
        let ns_id = NamespaceId::new(&ns_name).unwrap();

        let g1 = state
            .create(
                &auth,
                &ctx,
                0,
                definition_with(&ns_name, CoreKind::Content, "notes", schema_v1, profile_a),
            )
            .unwrap();
        prop_assert_eq!(g1, 1);

        let before_err = state.clone();
        let update_err = state.update(
            &auth,
            &ctx,
            1,
            definition_with(&ns_name, CoreKind::Content, "notes", schema_v2, profile_b),
        );
        prop_assert!(matches!(
            update_err,
            Err(RegistryStateError::StoreProfileChange {
                ref expected,
                ref found,
                ..
            }) if expected == profile_a && found == profile_b
        ), "expected Err(RegistryStateError::StoreProfileChange)");
        prop_assert_eq!(&state, &before_err);

        let g2 = state.revoke(&auth, &ctx, 1, &ns_id).unwrap();
        prop_assert_eq!(g2, 2);
        let g3 = state
            .create(
                &auth,
                &ctx,
                2,
                definition_with(&ns_name, CoreKind::Content, "notes", schema_v2, profile_b),
            )
            .unwrap();
        prop_assert_eq!(g3, 3);
        prop_assert_eq!(state.audit_log().len(), 3);
        prop_assert_eq!(state.audit_log()[1].mutation, MutationKind::Revoke);

        let encoded = state.encode().unwrap();
        let decoded = RegistryState::decode(&encoded).unwrap();
        prop_assert_eq!(decoded, state);
    }

    #[test]
    fn lease_expiry_early_renewal_and_cbor_roundtrip(
        ns_name in ns_name_strategy(),
        now in 1u64..=1_000_000,
        term1 in 2u64..=10_000,
        term2 in 1u64..=10_000,
        early_offset in 0u64..=10_000,
    ) {
        let mut state = RegistryState::new(RegistryId::server("audit-srv-2").unwrap());
        let auth = admin_authorizer();
        let ctx = admin_context();
        let ns_id = NamespaceId::new(&ns_name).unwrap();

        state
            .create(
                &auth,
                &ctx,
                0,
                definition_with(&ns_name, CoreKind::Content, "docs", 1, "redb"),
            )
            .unwrap();

        let g_grant = state
            .grant_lease(&auth, &ctx, 1, &ns_id, now, term1)
            .unwrap();
        prop_assert_eq!(g_grant, 2);

        let first_expiry = now + term1;
        let lease = state.lease(&ns_id).unwrap();
        prop_assert_eq!(lease.expires_at, first_expiry);
        prop_assert!(state.is_live(&ns_id, now));
        prop_assert!(!state.is_live(&ns_id, first_expiry));
        prop_assert_eq!(lease.remaining_ttl_ms(now), Some(term1 * 1_000));
        prop_assert!(matches!(
            state.resolve_live(&ns_id, first_expiry),
            Err(RegistryStateError::LeaseExpired { expires_at, now: read_now, .. })
                if expires_at == first_expiry && read_now == first_expiry
        ), "expected Err(RegistryStateError::LeaseExpired)");

        let renew_now = now + (early_offset % term1);
        prop_assert!(matches!(
            state.grant_lease(&auth, &ctx, 2, &ns_id, renew_now, term2),
            Err(RegistryStateError::LeaseLive { expires_at, .. }) if expires_at == first_expiry
        ), "expected Err(RegistryStateError::LeaseLive)");

        let g_renew = state
            .renew_lease(&auth, &ctx, 2, &ns_id, renew_now, term2)
            .unwrap();
        prop_assert_eq!(g_renew, 3);
        let extended_expiry = first_expiry + term2;
        prop_assert_eq!(state.lease(&ns_id).unwrap().expires_at, extended_expiry);
        prop_assert!(state.is_live(&ns_id, first_expiry));
        prop_assert!(!state.is_live(&ns_id, extended_expiry));

        prop_assert!(matches!(
            state.renew_lease(&auth, &ctx, 3, &ns_id, extended_expiry, term2),
            Err(RegistryStateError::LeaseExpired { expires_at, now: read_now, .. })
                if expires_at == extended_expiry && read_now == extended_expiry
        ), "expected Err(RegistryStateError::LeaseExpired)");

        let encoded = state.encode().unwrap();
        let decoded = RegistryState::decode(&encoded).unwrap();
        prop_assert_eq!(decoded, state);
    }

    #[test]
    fn resolution_cache_generation_invalidation_and_refresh(
        ns_name in ns_name_strategy(),
        schema_v1 in 1u64..=50,
        schema_v2 in 51u64..=100,
    ) {
        let mut state = RegistryState::new(RegistryId::server("audit-srv-3").unwrap());
        let auth = admin_authorizer();
        let ctx = admin_context();
        let ns_id = NamespaceId::new(&ns_name).unwrap();
        let authority = ServerAuthority::parse("EXAMPLE.test").unwrap();

        state
            .create(
                &auth,
                &ctx,
                0,
                definition_with(&ns_name, CoreKind::Content, "files", schema_v1, "redb"),
            )
            .unwrap();

        let mut cache = ResolutionCache::new();
        let first = cache.resolve(&state, authority.clone(), &ns_id).unwrap();
        prop_assert_eq!(first.registry_generation(), 1);
        prop_assert_eq!(first.schema_version(), schema_v1);
        prop_assert_eq!(cache.len(), 1);
        prop_assert!(cache.validate(&state, &first).is_ok());

        state
            .update(
                &auth,
                &ctx,
                1,
                definition_with(&ns_name, CoreKind::Content, "files", schema_v2, "redb"),
            )
            .unwrap();

        prop_assert!(matches!(
            cache.validate(&state, &first),
            Err(RegistryStateError::GenerationConflict { expected: 1, actual: 2 })
        ), "expected Err(RegistryStateError::GenerationConflict)");

        let refreshed = cache.resolve(&state, authority, &ns_id).unwrap();
        prop_assert_eq!(refreshed.registry_generation(), 2);
        prop_assert_eq!(refreshed.schema_version(), schema_v2);
        prop_assert_eq!(cache.len(), 1);

        state.revoke(&auth, &ctx, 2, &ns_id).unwrap();
        let dropped = cache.invalidate_stale(&state);
        prop_assert_eq!(dropped, 1);
        prop_assert!(cache.is_empty());
    }
}
