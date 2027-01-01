//! Pass 5 property-based audit suite for `id_store::namespace_registry` (run `034330`).
//!
//! Run telemetry:
//! - Active runtime model: Gemini (executing runtime only exposes the generic name `Gemini`)
//! - UTC timestamp: 2026-12-31T03:43:30Z
//! - Local timestamp: 2026-12-30T21:43:30-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-31T03:43:30Z|2026-12-30T21:43:30-06:00`
//! - Refs: #10257

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::id_namespace::ServerAuthority;
use id_core::namespace_definition::{
    CoreKind, NamespaceDefinition, NamespaceError, NamespaceId, RegistryId, Token,
};
use id_store::namespace_registry::{
    AdminScopeAuthorizer, LEGACY_STATE_VERSION, LeaseRecord, MutationContext, MutationKind,
    RegistryState, RegistryStateError, ResolutionCache, STATE_VERSION,
};
use proptest::prelude::*;

const ADMIN_SCOPE: &str = "registry-admin-034330";
const READER_SCOPE: &str = "registry-reader-034330";

fn err_case(err: impl std::fmt::Debug) -> TestCaseError {
    TestCaseError::fail(format!("unexpected error: {err:?}"))
}

fn ns_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,14}"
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

fn sorted_cbor_map(mut entries: Vec<(Value, Value)>) -> Value {
    entries.sort_by_cached_key(|(key, _)| encode_canonical(key).unwrap_or_default());
    Value::Map(entries)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_v1_legacy_decode_and_v2_roundtrip_preserve_state_and_reject_corrupt_leases(
        ns_a in ns_name_strategy(),
        ns_b in ns_name_strategy(),
        schema_a in 1u64..=100,
        now in 10u64..=5_000,
        term in 5u64..=500,
    ) {
        prop_assume!(ns_a != ns_b);
        prop_assert_eq!(STATE_VERSION, 2);
        prop_assert_eq!(LEGACY_STATE_VERSION, 1);

        let auth = AdminScopeAuthorizer::new(ADMIN_SCOPE);
        let admin = MutationContext::new("op-034330", "tenant-main", ADMIN_SCOPE).map_err(err_case)?;
        let reg_id = RegistryId::server("node-034330").map_err(err_case)?;
        let mut state = RegistryState::new(reg_id);

        let def_a = build_def(&ns_a, CoreKind::Content, "notes", schema_a, "redb").map_err(err_case)?;
        let ns_a_id = def_a.namespace.clone();
        let g1 = state.create(&auth, &admin, 0, def_a.clone()).map_err(err_case)?;
        prop_assert_eq!(g1, 1);
        let g2 = state
            .grant_lease(&auth, &admin, g1, &ns_a_id, now, term)
            .map_err(err_case)?;
        prop_assert_eq!(g2, 2);

        let encoded = state.encode().map_err(err_case)?;
        let decoded = RegistryState::decode(&encoded).map_err(err_case)?;
        prop_assert_eq!(&decoded, &state);

        // Legacy v1 state (without `leases`) decodes with every definition permanent.
        let v1_value = sorted_cbor_map(vec![
            (Value::Text("v".to_owned()), Value::UInt(LEGACY_STATE_VERSION)),
            (Value::Text("registry_kind".to_owned()), Value::Text("server".to_owned())),
            (Value::Text("registry".to_owned()), Value::Text("node-034330".to_owned())),
            (Value::Text("generation".to_owned()), Value::UInt(1)),
            (Value::Text("definitions".to_owned()), Value::Array(vec![def_a.to_value()])),
            (Value::Text("audit".to_owned()), Value::Array(Vec::new())),
        ]);
        let v1_state = RegistryState::from_value(&v1_value).map_err(err_case)?;
        prop_assert_eq!(v1_state.lease(&ns_a_id), None);
        prop_assert!(v1_state.is_live(&ns_a_id, u64::MAX));

        // Corrupt v2 state with an orphan lease for undefined `ns_b` must reject.
        let orphan_lease = sorted_cbor_map(vec![
            (Value::Text("namespace".to_owned()), Value::Text(ns_b)),
            (Value::Text("expires_at".to_owned()), Value::UInt(now + term)),
        ]);
        let bad_v2 = sorted_cbor_map(vec![
            (Value::Text("v".to_owned()), Value::UInt(STATE_VERSION)),
            (Value::Text("registry_kind".to_owned()), Value::Text("server".to_owned())),
            (Value::Text("registry".to_owned()), Value::Text("node-034330".to_owned())),
            (Value::Text("generation".to_owned()), Value::UInt(1)),
            (Value::Text("definitions".to_owned()), Value::Array(vec![def_a.to_value()])),
            (Value::Text("audit".to_owned()), Value::Array(Vec::new())),
            (Value::Text("leases".to_owned()), Value::Array(vec![orphan_lease])),
        ]);
        let matched_1 = matches!(
            RegistryState::from_value(&bad_v2),
            Err(RegistryStateError::Invalid { field: "leases", .. })
        );
        prop_assert!(matched_1);

        // Unsupported version must reject.
        let bad_ver = sorted_cbor_map(vec![
            (Value::Text("v".to_owned()), Value::UInt(99)),
            (Value::Text("registry_kind".to_owned()), Value::Text("server".to_owned())),
            (Value::Text("registry".to_owned()), Value::Text("node-034330".to_owned())),
            (Value::Text("generation".to_owned()), Value::UInt(0)),
            (Value::Text("definitions".to_owned()), Value::Array(Vec::new())),
            (Value::Text("audit".to_owned()), Value::Array(Vec::new())),
        ]);
        let matched_2 = matches!(
            RegistryState::from_value(&bad_ver),
            Err(RegistryStateError::UnsupportedVersion { version: 99 })
        );
        prop_assert!(matched_2);
    }

    #[test]
    fn prop_lease_remaining_ttl_ms_overflow_and_renew_extension_from_expiry(
        ns_name in ns_name_strategy(),
        now in 100u64..=10_000,
        term1 in 10u64..=1_000,
        term2 in 10u64..=1_000,
        advance in 1u64..=9,
    ) {
        let auth = AdminScopeAuthorizer::new(ADMIN_SCOPE);
        let admin = MutationContext::new("op-lease", "tenant-a", ADMIN_SCOPE).map_err(err_case)?;
        let mut state = RegistryState::new(RegistryId::server("lease-host").map_err(err_case)?);
        let def = build_def(&ns_name, CoreKind::Content, "docs", 1, "redb").map_err(err_case)?;
        let ns_id = def.namespace.clone();

        let g1 = state.create(&auth, &admin, 0, def).map_err(err_case)?;
        // Renew before any lease exists fails with NoLease atomically.
        let matched_3 = matches!(
            state.renew_lease(&auth, &admin, g1, &ns_id, now, term1),
            Err(RegistryStateError::NoLease { .. })
        );
        prop_assert!(matched_3);
        prop_assert_eq!(state.generation(), g1);

        // Zero-term grant fails atomically.
        let matched_4 = matches!(
            state.grant_lease(&auth, &admin, g1, &ns_id, now, 0),
            Err(RegistryStateError::Invalid { field: "lease_term", .. })
        );
        prop_assert!(matched_4);
        prop_assert_eq!(state.generation(), g1);

        let g2 = state.grant_lease(&auth, &admin, g1, &ns_id, now, term1).map_err(err_case)?;
        let first_expiry = now + term1;
        let expected_lease = Some(LeaseRecord { expires_at: first_expiry });
        prop_assert_eq!(state.lease(&ns_id), expected_lease);
        prop_assert_eq!(
            LeaseRecord { expires_at: first_expiry }.remaining_ttl_ms(now),
            Some(term1 * 1_000)
        );
        prop_assert_eq!(
            LeaseRecord { expires_at: first_expiry }.remaining_ttl_ms(first_expiry),
            Some(0)
        );
        // Remaining TTL overflow returns None rather than panicking.
        prop_assert_eq!(
            LeaseRecord { expires_at: u64::MAX }.remaining_ttl_ms(0),
            None
        );

        // Duplicate grant while live fails with LeaseLive.
        let early_now = now + advance;
        let matched_5 = matches!(
            state.grant_lease(&auth, &admin, g2, &ns_id, early_now, term2),
            Err(RegistryStateError::LeaseLive { expires_at, .. }) if expires_at == first_expiry
        );
        prop_assert!(matched_5);

        // Early renewal extends from `first_expiry`, never from `early_now`.
        let g3 = state
            .renew_lease(&auth, &admin, g2, &ns_id, early_now, term2)
            .map_err(err_case)?;
        let second_expiry = first_expiry + term2;
        let expected_lease = Some(LeaseRecord { expires_at: second_expiry });
        prop_assert_eq!(state.lease(&ns_id), expected_lease);
        prop_assert!(state.is_live(&ns_id, second_expiry - 1));
        prop_assert!(!state.is_live(&ns_id, second_expiry));
        let matched_6 = matches!(
            state.resolve_live(&ns_id, second_expiry),
            Err(RegistryStateError::LeaseExpired { expires_at, now: at, .. })
                if expires_at == second_expiry && at == second_expiry
        );
        prop_assert!(matched_6);

        // Renewal at or after expiry fails; re-grant after expiry succeeds.
        let matched_7 = matches!(
            state.renew_lease(&auth, &admin, g3, &ns_id, second_expiry, term1),
            Err(RegistryStateError::LeaseExpired { .. })
        );
        prop_assert!(matched_7);
        let g4 = state
            .grant_lease(&auth, &admin, g3, &ns_id, second_expiry, term1)
            .map_err(err_case)?;
        prop_assert_eq!(state.generation(), g4);
        prop_assert_eq!(
            state.lease(&ns_id),
            Some(LeaseRecord { expires_at: second_expiry + term1 })
        );
    }

    #[test]
    fn prop_resolution_cache_cross_registry_rejection_and_stale_invalidation(
        ns_name in ns_name_strategy(),
        v1 in 1u64..=50,
        v2 in 51u64..=100,
    ) {
        let auth = AdminScopeAuthorizer::new(ADMIN_SCOPE);
        let admin = MutationContext::new("op-cache", "tenant-c", ADMIN_SCOPE).map_err(err_case)?;
        let authority = ServerAuthority::parse("alpha.example.test").map_err(err_case)?;

        let mut server_state = RegistryState::new(RegistryId::server("srv-alpha").map_err(err_case)?);
        let mut handle_state = RegistryState::new(RegistryId::handle("hdl-alpha").map_err(err_case)?);

        let def_1 = build_def(&ns_name, CoreKind::Content, "h1", v1, "redb").map_err(err_case)?;
        let ns_id = def_1.namespace.clone();
        let g1 = server_state.create(&auth, &admin, 0, def_1.clone()).map_err(err_case)?;
        let _ = handle_state.create(&auth, &admin, 0, def_1).map_err(err_case)?;

        let mut cache = ResolutionCache::new();
        let ctx_srv = cache.resolve(&server_state, authority.clone(), &ns_id).map_err(err_case)?;
        prop_assert_eq!(ctx_srv.registry_generation(), g1);
        prop_assert_eq!(cache.len(), 1);

        // Same generation on a different registry must fail validate with Invalid.
        let matched_8 = matches!(
            cache.validate(&handle_state, &ctx_srv),
            Err(RegistryStateError::Invalid { field: "resolution_context", .. })
        );
        prop_assert!(matched_8);

        // Mutating server_state invalidates the old generation and refreshes on resolve.
        let def_2 = build_def(&ns_name, CoreKind::Content, "h2", v2, "redb").map_err(err_case)?;
        let g2 = server_state.update(&auth, &admin, g1, def_2).map_err(err_case)?;
        let matched_9 = matches!(
            cache.validate(&server_state, &ctx_srv),
            Err(RegistryStateError::GenerationConflict { expected, actual })
                if expected == g1 && actual == g2
        );
        prop_assert!(matched_9);
        let refreshed = cache.resolve(&server_state, authority.clone(), &ns_id).map_err(err_case)?;
        prop_assert_eq!(refreshed.registry_generation(), g2);
        prop_assert_eq!(refreshed.schema_version(), v2);
        prop_assert_eq!(cache.len(), 1);

        // After revoke, invalidate_stale drops the entry and resolve fails.
        let _ = server_state.revoke(&auth, &admin, g2, &ns_id).map_err(err_case)?;
        prop_assert_eq!(cache.invalidate_stale(&server_state), 1);
        prop_assert!(cache.is_empty());
        prop_assert!(cache.resolve(&server_state, authority, &ns_id).is_err());
    }

    #[test]
    fn prop_auth_precedes_generation_and_core_profile_immutability(
        ns_name in ns_name_strategy(),
        wrong_gen in 5u64..=50,
    ) {
        let auth = AdminScopeAuthorizer::new(ADMIN_SCOPE);
        let admin = MutationContext::new("op-admin", "tenant-x", ADMIN_SCOPE).map_err(err_case)?;
        let reader = MutationContext::new("op-read", "tenant-x", READER_SCOPE).map_err(err_case)?;
        let mut state = RegistryState::new(RegistryId::server("srv-auth").map_err(err_case)?);

        let def = build_def(&ns_name, CoreKind::Content, "h1", 1, "redb").map_err(err_case)?;
        let ns_id = def.namespace.clone();

        // Unauthorized caller with wrong expected generation still gets Unauthorized first.
        let matched_10 = matches!(
            state.create(&auth, &reader, wrong_gen, def.clone()),
            Err(RegistryStateError::Unauthorized { mutation: MutationKind::Create, .. })
        );
        prop_assert!(matched_10);
        prop_assert_eq!(state.generation(), 0);
        prop_assert!(state.audit_log().is_empty());

        let g1 = state.create(&auth, &admin, 0, def).map_err(err_case)?;
        let bad_core = build_def(&ns_name, CoreKind::Array, "h1", 2, "redb").map_err(err_case)?;
        let matched_11 = matches!(
            state.update(&auth, &admin, g1, bad_core),
            Err(RegistryStateError::CoreChange { expected: CoreKind::Content, found: CoreKind::Array, .. })
        );
        prop_assert!(matched_11);

        let bad_profile = build_def(&ns_name, CoreKind::Content, "h1", 2, "indexeddb").map_err(err_case)?;
        let matched_12 = matches!(
            state.update(&auth, &admin, g1, bad_profile),
            Err(RegistryStateError::StoreProfileChange { .. })
        );
        prop_assert!(matched_12);
        prop_assert_eq!(state.generation(), g1);
        prop_assert_eq!(state.audit_log().len(), 1);

        // Grant lease, revoke, then re-create: old lease must be cleared.
        let g2 = state.grant_lease(&auth, &admin, g1, &ns_id, 10, 20).map_err(err_case)?;
        let g3 = state.revoke(&auth, &admin, g2, &ns_id).map_err(err_case)?;
        let def_recreated = build_def(&ns_name, CoreKind::Array, "h2", 1, "indexeddb").map_err(err_case)?;
        let g4 = state.create(&auth, &admin, g3, def_recreated).map_err(err_case)?;
        prop_assert_eq!(g4, 4);
        prop_assert_eq!(state.lease(&ns_id), None);
        prop_assert!(state.is_live(&ns_id, u64::MAX));
    }
}
