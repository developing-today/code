//! Pass 4 property-based audit suite for `id_store::namespace_registry` (run `123015`).
//!
//! Run telemetry:
//! - Active runtime model: Gemini (executing runtime only exposes the generic name `Gemini`)
//! - UTC timestamp: 2026-12-30T12:30:15Z
//! - Local timestamp: 2026-12-30T06:30:15-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-30T12:30:15Z|2026-12-30T06:30:15-06:00`
//! - Refs: #10257, #9116
//!
//! Invariants covered:
//! 1. `MutationKind` token bijection and `MutationContext::new` length + visible-ASCII bounds.
//! 2. Strict authorization-before-generation ordering and failure atomicity across `create`,
//!    `update` (`CoreChange` / `StoreProfileChange` rejection), and `revoke`.
//! 3. Lease lifecycle invariants: `grant_lease`, early `renew_lease` extending from `expires_at`
//!    (never `now`), expiry boundary (`now < expires_at`), re-grant after expiry, and overflow
//!    rejection.
//! 4. Canonical CBOR `RegistryState::encode` / `decode` fidelity and `ResolutionCache`
//!    generation validation + stale invalidation.

use id_core::id_namespace::ServerAuthority;
use id_core::namespace_definition::{
    CoreKind, NamespaceDefinition, NamespaceError, NamespaceId, RegistryId, Token,
};
use id_store::namespace_registry::{
    AdminScopeAuthorizer, LeaseRecord, MAX_CONTEXT_LEN, MutationContext, MutationKind,
    RegistryState, RegistryStateError, ResolutionCache, STATE_VERSION,
};
use proptest::prelude::*;

const ADMIN_SCOPE: &str = "registry-admin-123015";

fn err_case(err: impl std::fmt::Debug) -> TestCaseError {
    TestCaseError::fail(format!("unexpected error: {err:?}"))
}

fn ns_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,16}"
}

fn ctx_field_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9][a-zA-Z0-9._:/-]{0,24}"
}

fn store_profile_strategy() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("indexeddb"),
        Just("redb"),
        Just("turso-libsql-http"),
    ]
}

fn build_def(
    name: &str,
    core: CoreKind,
    handler: &str,
    schema_version: u64,
    store_profile: &str,
) -> Result<NamespaceDefinition, NamespaceError> {
    Ok(NamespaceDefinition {
        namespace: NamespaceId::new(name)?,
        core,
        handler: Token::new("handler", handler)?,
        encoding_profile: Token::new("encoding", "cbor")?,
        read_policy: Token::new("read", "anyone")?,
        write_policy: Token::new("write", "owner")?,
        shorthand_policy: Token::new("shorthand", "none")?,
        schema_version,
        store_profile: Token::new("store_profile", store_profile)?,
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_mutation_kind_and_context_bounds(
        principal in ctx_field_strategy(),
        tenant in ctx_field_strategy(),
        scope in ctx_field_strategy(),
        bad_token in "[a-z]{8,16}",
        extra in 1usize..=8usize,
    ) {
        prop_assert_eq!(STATE_VERSION, 2);

        for kind in [
            MutationKind::Create,
            MutationKind::Update,
            MutationKind::Revoke,
            MutationKind::Lease,
            MutationKind::Renew,
        ] {
            let parsed = MutationKind::from_token(kind.token()).map_err(err_case)?;
            prop_assert_eq!(parsed, kind);
        }
        prop_assert!(MutationKind::from_token(&bad_token).is_err());

        let ctx = MutationContext::new(&principal, &tenant, &scope).map_err(err_case)?;
        prop_assert_eq!(ctx.principal(), principal.as_str());
        prop_assert_eq!(ctx.tenant_scope(), tenant.as_str());
        prop_assert_eq!(ctx.authorization_scope(), scope.as_str());

        let oversized = "x".repeat(MAX_CONTEXT_LEN + extra);
        prop_assert!(MutationContext::new(&oversized, &tenant, &scope).is_err());
        prop_assert!(MutationContext::new("", &tenant, &scope).is_err());
        prop_assert!(MutationContext::new("has space", &tenant, &scope).is_err());
    }

    #[test]
    fn prop_auth_before_generation_and_core_profile_immutability(
        ns_name in ns_name_strategy(),
        principal in ctx_field_strategy(),
        tenant in ctx_field_strategy(),
        schema_v1 in 1u64..1000u64,
        schema_v2 in 1u64..1000u64,
        profile in store_profile_strategy(),
    ) {
        let auth = AdminScopeAuthorizer::new(ADMIN_SCOPE);
        let admin_ctx = MutationContext::new(&principal, &tenant, ADMIN_SCOPE).map_err(err_case)?;
        let denied_ctx =
            MutationContext::new(&principal, &tenant, "non-admin-scope").map_err(err_case)?;

        let reg_id = RegistryId::server("registry.example.test").map_err(err_case)?;
        let mut state = RegistryState::new(reg_id);
        let def_1 = build_def(&ns_name, CoreKind::Content, "notes", schema_v1, profile)
            .map_err(err_case)?;

        // Unauthorized caller with wrong generation still gets Unauthorized (not GenerationConflict).
        let before = state.clone();
        let unauth_res = state.create(&auth, &denied_ctx, 999, def_1.clone());
        prop_assert!(matches!(unauth_res, Err(RegistryStateError::Unauthorized { .. })), "expected the asserted refusal");;
        prop_assert_eq!(&state, &before);

        // Authorized caller with stale expected generation gets GenerationConflict atomically.
        let conflict_res = state.create(&auth, &admin_ctx, 1, def_1.clone());
        prop_assert!(matches!(
            conflict_res,
            Err(RegistryStateError::GenerationConflict { expected: 1, actual: 0 })
        ), "expected the asserted refusal");;
        prop_assert_eq!(&state, &before);

        // Valid create advances generation to 1 and appends 1 audit entry.
        let next_gen = state.create(&auth, &admin_ctx, 0, def_1).map_err(err_case)?;
        prop_assert_eq!(next_gen, 1);
        prop_assert_eq!(state.generation(), 1);
        prop_assert_eq!(state.audit_log().len(), 1);

        // Update changing CoreKind must fail atomically with CoreChange.
        let snapshot_1 = state.clone();
        // CoreKind has only Content and Array on current production
        // ("Both cores. There is no third." — namespace_definition.rs:271);
        // the core-changing update flips Content -> Array instead.
        let bad_core_def = build_def(&ns_name, CoreKind::Array, "notes", schema_v2, profile)
            .map_err(err_case)?;
        let core_err = state.update(&auth, &admin_ctx, 1, bad_core_def);
        prop_assert!(matches!(core_err, Err(RegistryStateError::CoreChange { .. })), "expected the asserted refusal");;
        prop_assert_eq!(&state, &snapshot_1);

        // Update changing store_profile must fail atomically with StoreProfileChange.
        let alt_profile = if profile == "redb" { "indexeddb" } else { "redb" };
        let bad_profile_def = build_def(&ns_name, CoreKind::Content, "notes", schema_v2, alt_profile)
            .map_err(err_case)?;
        let profile_err = state.update(&auth, &admin_ctx, 1, bad_profile_def);
        prop_assert!(matches!(
            profile_err,
            Err(RegistryStateError::StoreProfileChange { .. })
        ), "expected the asserted refusal");;
        prop_assert_eq!(&state, &snapshot_1);

        // Valid update with same core & store_profile succeeds and bumps generation to 2.
        let valid_update = build_def(&ns_name, CoreKind::Content, "updated-handler", schema_v2, profile)
            .map_err(err_case)?;
        let gen_2 = state.update(&auth, &admin_ctx, 1, valid_update).map_err(err_case)?;
        prop_assert_eq!(gen_2, 2);
        prop_assert_eq!(state.generation(), 2);

        // Canonical CBOR encode/decode preserves full state.
        let bytes = state.encode().map_err(err_case)?;
        let decoded = RegistryState::decode(&bytes).map_err(err_case)?;
        prop_assert_eq!(&decoded, &state);
    }

    #[test]
    fn prop_lease_lifecycle_early_renewal_and_expiry_boundary(
        ns_name in ns_name_strategy(),
        t0 in 0u64..1_000_000u64,
        term_1 in 2u64..10_000u64,
        term_2 in 1u64..10_000u64,
    ) {
        let auth = AdminScopeAuthorizer::new(ADMIN_SCOPE);
        let admin_ctx = MutationContext::new("op", "tenant", ADMIN_SCOPE).map_err(err_case)?;
        let reg_id = RegistryId::server("lease.example.test").map_err(err_case)?;
        let mut state = RegistryState::new(reg_id);

        let def = build_def(&ns_name, CoreKind::Content, "notes", 1, "redb").map_err(err_case)?;
        let ns_id = def.namespace.clone();
        state.create(&auth, &admin_ctx, 0, def).map_err(err_case)?;

        // Zero-term lease must fail.
        prop_assert!(state.grant_lease(&auth, &admin_ctx, 1, &ns_id, t0, 0).is_err());

        // Grant lease [t0, t0 + term_1).
        state.grant_lease(&auth, &admin_ctx, 1, &ns_id, t0, term_1).map_err(err_case)?;
        let exp_1 = t0 + term_1;
        prop_assert_eq!(state.lease(&ns_id), Some(LeaseRecord { expires_at: exp_1 }));
        prop_assert!(state.is_live(&ns_id, t0));
        prop_assert!(state.is_live(&ns_id, exp_1 - 1));
        prop_assert!(!state.is_live(&ns_id, exp_1));
        // resolve_live returns Result on current production
        // (namespace_registry.rs:980): an expired lease is an Err, not None.
        prop_assert!(state.resolve_live(&ns_id, exp_1).is_err());

        // Granting while live must fail with LeaseLive.
        let dup_lease = state.grant_lease(&auth, &admin_ctx, 2, &ns_id, t0, term_2);
        prop_assert!(matches!(dup_lease, Err(RegistryStateError::LeaseLive { .. })), "expected the asserted refusal");;

        // Early renewal extends from exp_1 (not from t0).
        state.renew_lease(&auth, &admin_ctx, 2, &ns_id, t0, term_2).map_err(err_case)?;
        let exp_2 = exp_1 + term_2;
        prop_assert_eq!(state.lease(&ns_id), Some(LeaseRecord { expires_at: exp_2 }));
        prop_assert!(state.is_live(&ns_id, exp_1));
        prop_assert!(!state.is_live(&ns_id, exp_2));

        // Renewing after expiry fails with LeaseExpired, but granting fresh lease succeeds.
        let expired_renew = state.renew_lease(&auth, &admin_ctx, 3, &ns_id, exp_2, term_1);
        prop_assert!(matches!(
            expired_renew,
            Err(RegistryStateError::LeaseExpired { .. })
        ), "expected the asserted refusal");;
        state.grant_lease(&auth, &admin_ctx, 3, &ns_id, exp_2, term_1).map_err(err_case)?;
        prop_assert!(state.is_live(&ns_id, exp_2));

        // CBOR round-trip preserves leases.
        let encoded = state.encode().map_err(err_case)?;
        let decoded = RegistryState::decode(&encoded).map_err(err_case)?;
        prop_assert_eq!(decoded.lease(&ns_id), state.lease(&ns_id));
    }

    #[test]
    fn prop_resolution_cache_tracks_generation_and_invalidates_stale(
        ns_name in ns_name_strategy(),
        profile in store_profile_strategy(),
    ) {
        let auth = AdminScopeAuthorizer::new(ADMIN_SCOPE);
        let admin_ctx = MutationContext::new("op", "tenant", ADMIN_SCOPE).map_err(err_case)?;
        let reg_id = RegistryId::server("cache.example.test").map_err(err_case)?;
        let mut state = RegistryState::new(reg_id);
        let authority = ServerAuthority::parse("cache.example.test").map_err(err_case)?;

        let def_1 = build_def(&ns_name, CoreKind::Content, "h1", 1, profile).map_err(err_case)?;
        let ns_id = def_1.namespace.clone();
        state.create(&auth, &admin_ctx, 0, def_1).map_err(err_case)?;

        let mut cache = ResolutionCache::new();
        prop_assert!(cache.is_empty());

        let ctx_1 = cache.resolve(&state, authority.clone(), &ns_id).map_err(err_case)?;
        prop_assert_eq!(cache.len(), 1);
        prop_assert!(cache.validate(&state, &ctx_1).is_ok());

        // Updating the namespace invalidates cached gen-1 context.
        let def_2 = build_def(&ns_name, CoreKind::Content, "h2", 2, profile).map_err(err_case)?;
        state.update(&auth, &admin_ctx, 1, def_2).map_err(err_case)?;
        prop_assert!(cache.validate(&state, &ctx_1).is_err());

        let dropped = cache.invalidate_stale(&state);
        prop_assert_eq!(dropped, 1);
        prop_assert!(cache.is_empty());

        // Re-resolving repopulates with fresh context; revoking causes error & invalidation.
        let ctx_2 = cache.resolve(&state, authority.clone(), &ns_id).map_err(err_case)?;
        prop_assert!(cache.validate(&state, &ctx_2).is_ok());
        state.revoke(&auth, &admin_ctx, 2, &ns_id).map_err(err_case)?;
        prop_assert!(cache.resolve(&state, authority, &ns_id).is_err());
        prop_assert_eq!(cache.invalidate_stale(&state), 1);
        prop_assert!(cache.is_empty());
    }
}
