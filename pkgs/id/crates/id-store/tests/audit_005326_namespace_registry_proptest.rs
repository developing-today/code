//! Property-based tests for `id_store::namespace_registry` (run `005326`, Refs #10257, Refs #9116).
//!
//! Covers `MutationKind` token round-trips, `MutationContext` validation, `LeaseRecord`
//! liveness and remaining-TTL arithmetic, `RegistryState` generation/audit/lease/CBOR
//! invariants, and `ResolutionCache` staleness validation.

use id_core::id_namespace::ServerAuthority;
use id_core::namespace_definition::{
    CoreKind, NamespaceDefinition, NamespaceId, RegistryId, Token,
};
use id_store::namespace_registry::{
    AdminScopeAuthorizer, LeaseRecord, MAX_CONTEXT_LEN, MutationContext, MutationKind,
    RegistryState, RegistryStateError, ResolutionCache,
};
use proptest::prelude::*;

const ADMIN_SCOPE: &str = "registry-admin";

fn valid_ident_strategy() -> impl Strategy<Value = String> {
    // NamespaceId's contract is a letter followed by letters, digits or
    // hyphens (id_core::namespace_definition::is_name_rest) — underscores
    // are not permitted in namespace names, so the generator must not
    // produce them (minimal failing case was ns_name = "a_").
    "[a-z][a-z0-9-]{1,18}".prop_map(String::from)
}

fn valid_context_field_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9][a-zA-Z0-9._:/-]{0,31}".prop_map(String::from)
}

fn make_definition(
    name: &str,
    core: CoreKind,
    schema_version: u64,
    store_profile: &str,
) -> Result<NamespaceDefinition, String> {
    let namespace = NamespaceId::new(name).map_err(|err| err.to_string())?;
    let handler = Token::new("handler", "notes").map_err(|err| err.to_string())?;
    let encoding_profile = Token::new("encoding", "text").map_err(|err| err.to_string())?;
    let read_policy = Token::new("read", "anyone").map_err(|err| err.to_string())?;
    let write_policy = Token::new("write", "owner").map_err(|err| err.to_string())?;
    let shorthand_policy = Token::new("shorthand", "none").map_err(|err| err.to_string())?;
    let store_profile =
        Token::new("store_profile", store_profile).map_err(|err| err.to_string())?;
    Ok(NamespaceDefinition {
        namespace,
        core,
        handler,
        encoding_profile,
        read_policy,
        write_policy,
        shorthand_policy,
        schema_version,
        store_profile,
    })
}

proptest! {
    #[test]
    fn mutation_kind_token_roundtrip_and_unknown_rejected(bad in "[a-z]{1,12}") {
        for kind in [
            MutationKind::Create,
            MutationKind::Update,
            MutationKind::Revoke,
            MutationKind::Lease,
            MutationKind::Renew,
        ] {
            let parsed = MutationKind::from_token(kind.token());
            prop_assert_eq!(parsed, Ok(kind));
        }

        if !matches!(bad.as_str(), "create" | "update" | "revoke" | "lease" | "renew") {
            let err = MutationKind::from_token(&bad);
            prop_assert!(matches!(
                err,
                Err(RegistryStateError::Invalid { field: "mutation", .. })
            ), "expected Err");
        }
    }

    #[test]
    fn mutation_context_validation_boundaries(
        principal in valid_context_field_strategy(),
        tenant in valid_context_field_strategy(),
        scope in valid_context_field_strategy(),
        extra_len in 1usize..32usize,
    ) {
        let Ok(ctx) = MutationContext::new(&principal, &tenant, &scope) else {
            return Err(TestCaseError::fail("expected valid MutationContext"));
        };
        prop_assert_eq!(ctx.principal(), principal.as_str());
        prop_assert_eq!(ctx.tenant_scope(), tenant.as_str());
        prop_assert_eq!(ctx.authorization_scope(), scope.as_str());

        prop_assert!(matches!(
            MutationContext::new("   ", &tenant, &scope),
            Err(RegistryStateError::InvalidContext { field: "principal", .. })
        ), "expected the asserted condition to hold");
        prop_assert!(matches!(
            MutationContext::new(&principal, "", &scope),
            Err(RegistryStateError::InvalidContext { field: "tenant_scope", .. })
        ), "expected the asserted condition to hold");
        prop_assert!(matches!(
            MutationContext::new(&principal, &tenant, "\t"),
            Err(RegistryStateError::InvalidContext { field: "authorization_scope", .. })
        ), "expected the asserted condition to hold");

        let with_ctrl = format!("{principal}\n");
        prop_assert!(matches!(
            MutationContext::new(&with_ctrl, &tenant, &scope),
            Err(RegistryStateError::InvalidContext { field: "principal", .. })
        ), "expected the asserted condition to hold");

        let oversized = "a".repeat(MAX_CONTEXT_LEN + extra_len);
        prop_assert!(matches!(
            MutationContext::new(&oversized, &tenant, &scope),
            Err(RegistryStateError::InvalidContext { field: "principal", .. })
        ), "expected the asserted condition to hold");
    }

    #[test]
    fn lease_record_liveness_and_remaining_ttl_ms_boundary(
        expires_at in any::<u64>(),
        now in any::<u64>(),
    ) {
        let lease = LeaseRecord { expires_at };
        prop_assert_eq!(lease.is_live(now), now < expires_at);
        prop_assert_eq!(
            lease.remaining_ttl_ms(now),
            expires_at.saturating_sub(now).checked_mul(1_000)
        );
    }

    #[test]
    fn registry_state_mutations_leases_guards_and_cbor_roundtrip(
        ns_name in valid_ident_strategy(),
        initial_schema in 1u64..100u64,
        updated_schema in 1u64..100u64,
        now in 0u64..10_000u64,
        term_a in 1u64..10_000u64,
        term_b in 1u64..10_000u64,
    ) {
        let Ok(reg_id) = RegistryId::server("node-1") else {
            return Err(TestCaseError::fail("failed to construct RegistryId"));
        };
        let Ok(admin_ctx) = MutationContext::new("op", "tenant-a", ADMIN_SCOPE) else {
            return Err(TestCaseError::fail("failed to construct admin MutationContext"));
        };
        let Ok(reader_ctx) = MutationContext::new("op", "tenant-a", "registry-read") else {
            return Err(TestCaseError::fail("failed to construct reader MutationContext"));
        };
        let authorizer = AdminScopeAuthorizer::new(ADMIN_SCOPE);

        let Ok(def1) = make_definition(&ns_name, CoreKind::Content, initial_schema, "redb") else {
            return Err(TestCaseError::fail("failed to construct initial NamespaceDefinition"));
        };
        let Ok(def2) = make_definition(&ns_name, CoreKind::Content, updated_schema, "redb") else {
            return Err(TestCaseError::fail("failed to construct updated NamespaceDefinition"));
        };
        let Ok(bad_profile) = make_definition(&ns_name, CoreKind::Content, updated_schema, "turso") else {
            return Err(TestCaseError::fail("failed to construct bad_profile NamespaceDefinition"));
        };
        let ns_id = def1.namespace.clone();

        let mut state = RegistryState::new(reg_id);
        prop_assert_eq!(state.generation(), 0);
        prop_assert!(state.audit_log().is_empty());

        // Unauthorized create must not mutate state.
        let unauth = state.create(&authorizer, &reader_ctx, 0, def1.clone());
        prop_assert!(matches!(unauth, Err(RegistryStateError::Unauthorized { .. })), "expected Err");
        prop_assert_eq!(state.generation(), 0);

        // Wrong expected generation must not mutate state.
        let stale = state.create(&authorizer, &admin_ctx, 1, def1.clone());
        prop_assert!(matches!(
            stale,
            Err(RegistryStateError::GenerationConflict { expected: 1, actual: 0 })
        ), "expected Err");
        prop_assert_eq!(state.generation(), 0);

        // Authorized create succeeds -> gen 1.
        let Ok(g1) = state.create(&authorizer, &admin_ctx, 0, def1) else {
            return Err(TestCaseError::fail("expected create to succeed"));
        };
        prop_assert_eq!(g1, 1);
        prop_assert_eq!(state.generation(), 1);
        prop_assert!(state.is_live(&ns_id, now));

        // Store profile change on update must be rejected without advancing generation.
        let prof_err = state.update(&authorizer, &admin_ctx, g1, bad_profile);
        prop_assert!(matches!(prof_err, Err(RegistryStateError::StoreProfileChange { .. })), "expected Err");
        prop_assert_eq!(state.generation(), 1);

        // Authorized update -> gen 2.
        let Ok(g2) = state.update(&authorizer, &admin_ctx, g1, def2) else {
            return Err(TestCaseError::fail("expected update to succeed"));
        };
        prop_assert_eq!(g2, 2);

        // Zero lease term must be rejected.
        let zero_err = state.grant_lease(&authorizer, &admin_ctx, g2, &ns_id, now, 0);
        prop_assert!(matches!(
            zero_err,
            Err(RegistryStateError::Invalid { field: "lease_term", .. })
        ), "expected Err");
        prop_assert_eq!(state.generation(), 2);

        // Grant lease -> gen 3.
        let Ok(g3) = state.grant_lease(&authorizer, &admin_ctx, g2, &ns_id, now, term_a) else {
            return Err(TestCaseError::fail("expected grant_lease to succeed"));
        };
        prop_assert_eq!(g3, 3);
        let first_expiry = now + term_a;
        prop_assert_eq!(state.lease(&ns_id), Some(LeaseRecord { expires_at: first_expiry }));
        prop_assert!(state.resolve_live(&ns_id, now).is_ok());
        prop_assert!(matches!(
            state.resolve_live(&ns_id, first_expiry),
            Err(RegistryStateError::LeaseExpired { .. })
        ), "expected first_expiry");

        // Renew while live -> gen 4.
        let Ok(g4) = state.renew_lease(&authorizer, &admin_ctx, g3, &ns_id, now, term_b) else {
            return Err(TestCaseError::fail("expected renew_lease to succeed"));
        };
        prop_assert_eq!(g4, 4);
        prop_assert_eq!(
            state.lease(&ns_id),
            Some(LeaseRecord { expires_at: first_expiry + term_b })
        );

        // Canonical CBOR roundtrip preserves full state (definitions, generation, audit, leases).
        let Ok(encoded) = state.encode() else {
            return Err(TestCaseError::fail("expected RegistryState::encode to succeed"));
        };
        let Ok(decoded) = RegistryState::decode(&encoded) else {
            return Err(TestCaseError::fail("expected RegistryState::decode to succeed"));
        };
        prop_assert_eq!(&decoded, &state);
        prop_assert_eq!(decoded.audit_log().len(), 4);

        // Revoke removes definition and lease -> gen 5.
        let Ok(g5) = state.revoke(&authorizer, &admin_ctx, g4, &ns_id) else {
            return Err(TestCaseError::fail("expected revoke to succeed"));
        };
        prop_assert_eq!(g5, 5);
        prop_assert!(state.lease(&ns_id).is_none());
        prop_assert!(!state.is_live(&ns_id, now));
        prop_assert_eq!(state.audit_log().len(), 5);
    }

    #[test]
    fn resolution_cache_tracks_generation_and_invalidates_stale(
        ns_name in valid_ident_strategy(),
        schema_a in 1u64..50u64,
        schema_b in 51u64..100u64,
    ) {
        let Ok(reg_id) = RegistryId::server("node-2") else {
            return Err(TestCaseError::fail("failed to construct RegistryId"));
        };
        let Ok(authority) = ServerAuthority::parse("example.invalid") else {
            return Err(TestCaseError::fail("failed to parse ServerAuthority"));
        };
        let Ok(admin_ctx) = MutationContext::new("op", "tenant-a", ADMIN_SCOPE) else {
            return Err(TestCaseError::fail("failed to construct admin MutationContext"));
        };
        let authorizer = AdminScopeAuthorizer::new(ADMIN_SCOPE);

        let Ok(def1) = make_definition(&ns_name, CoreKind::Content, schema_a, "redb") else {
            return Err(TestCaseError::fail("failed to construct def1"));
        };
        let Ok(def2) = make_definition(&ns_name, CoreKind::Content, schema_b, "redb") else {
            return Err(TestCaseError::fail("failed to construct def2"));
        };
        let ns_id = def1.namespace.clone();

        let mut state = RegistryState::new(reg_id);
        let Ok(g1) = state.create(&authorizer, &admin_ctx, 0, def1) else {
            return Err(TestCaseError::fail("expected create to succeed"));
        };

        let mut cache = ResolutionCache::new();
        prop_assert!(cache.is_empty());
        let Ok(ctx1) = cache.resolve(&state, authority.clone(), &ns_id) else {
            return Err(TestCaseError::fail("expected cache resolve to succeed"));
        };
        prop_assert_eq!(cache.len(), 1);
        prop_assert_eq!(ctx1.registry_generation(), g1);
        prop_assert_eq!(ctx1.schema_version(), schema_a);
        prop_assert!(cache.validate(&state, &ctx1).is_ok());

        let Ok(g2) = state.update(&authorizer, &admin_ctx, g1, def2) else {
            return Err(TestCaseError::fail("expected update to succeed"));
        };
        prop_assert!(matches!(
            cache.validate(&state, &ctx1),
            Err(RegistryStateError::GenerationConflict { expected: 1, actual: 2 })
        ), "expected the asserted condition to hold");

        let dropped = cache.invalidate_stale(&state);
        prop_assert_eq!(dropped, 1);
        prop_assert!(cache.is_empty());

        let Ok(ctx2) = cache.resolve(&state, authority, &ns_id) else {
            return Err(TestCaseError::fail("expected refreshed resolve to succeed"));
        };
        prop_assert_eq!(ctx2.registry_generation(), g2);
        prop_assert_eq!(ctx2.schema_version(), schema_b);
    }
}
