//! Property-based audit tests for `id_store::namespace_registry`.
//!
//! Validates `MutationKind` token round-trips, `MutationContext` visible-ASCII
//! and length bounds, `LeaseRecord` liveness and `remaining_ttl_ms` overflow
//! boundaries, authorization-before-generation ordering and failure atomicity,
//! lease grant/renew/expiry/re-grant/overflow lifecycles, canonical CBOR
//! persistence round-trips and schema rejection, and `ResolutionCache`
//! generation validation and stale invalidation.

use id_core::canonical_cbor::Value;
use id_core::id_namespace::ServerAuthority;
use id_core::namespace_definition::{
    CoreKind, NamespaceDefinition, NamespaceError, NamespaceId, RegistryId, Token,
};
use id_store::namespace_registry::{
    AdminScopeAuthorizer, LeaseRecord, MAX_CONTEXT_LEN, MutationContext, MutationKind,
    RegistryState, RegistryStateError, ResolutionCache, STATE_VERSION,
};
use proptest::prelude::*;

fn map_state_err(err: RegistryStateError) -> TestCaseError {
    TestCaseError::fail(format!("unexpected RegistryStateError: {err:?}"))
}

fn map_ns_err(err: NamespaceError) -> TestCaseError {
    TestCaseError::fail(format!("unexpected NamespaceError: {err:?}"))
}

fn make_definition(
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
        encoding_profile: Token::new("encoding", "text")?,
        read_policy: Token::new("read", "anyone")?,
        write_policy: Token::new("write", "owner")?,
        shorthand_policy: Token::new("shorthand", "none")?,
        schema_version,
        store_profile: Token::new("store_profile", store_profile)?,
    })
}

fn visible_ascii_strategy(min_len: usize, max_len: usize) -> impl Strategy<Value = String> {
    proptest::collection::vec(0x21u8..=0x7eu8, min_len..=max_len)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap_or_default())
}

fn ns_name_strategy() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("docs"),
        Just("notes"),
        Just("media"),
        Just("chat"),
        Just("worlds"),
    ]
}

fn core_kind_strategy() -> impl Strategy<Value = CoreKind> {
    prop_oneof![Just(CoreKind::Content), Just(CoreKind::Array)]
}

fn mutation_kind_strategy() -> impl Strategy<Value = MutationKind> {
    prop_oneof![
        Just(MutationKind::Create),
        Just(MutationKind::Update),
        Just(MutationKind::Revoke),
        Just(MutationKind::Lease),
        Just(MutationKind::Renew),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn mutation_kind_token_roundtrip_and_invalid_rejection(
        kind in mutation_kind_strategy(),
        bad_token in "[a-z0-9_-]{0,16}".prop_filter(
            "exclude valid mutation tokens",
            |s| !matches!(s.as_str(), "create" | "update" | "revoke" | "lease" | "renew"),
        ),
    ) {
        let token = kind.token();
        prop_assert_eq!(MutationKind::from_token(token).map_err(map_state_err)?, kind);
        prop_assert_eq!(format!("{kind}"), token);

        let rejected = MutationKind::from_token(&bad_token);
        prop_assert!(matches!(
            rejected,
            Err(RegistryStateError::Invalid {
                field: "mutation",
                ..
            })
        ), "expected the asserted registry error variant");
    }

    #[test]
    fn mutation_context_enforces_visible_ascii_and_max_len_bounds(
        principal in visible_ascii_strategy(1, 32),
        tenant in visible_ascii_strategy(1, 32),
        scope in visible_ascii_strategy(1, 32),
        extra_len in 1usize..=16,
        bad_char in prop_oneof![Just(' '), Just('\t'), Just('\n'), Just('\0'), Just('é')],
    ) {
        let ctx = MutationContext::new(principal.clone(), tenant.clone(), scope.clone())
            .map_err(map_state_err)?;
        prop_assert_eq!(ctx.principal(), principal.as_str());
        prop_assert_eq!(ctx.tenant_scope(), tenant.as_str());
        prop_assert_eq!(ctx.authorization_scope(), scope.as_str());

        let exact_max = "a".repeat(MAX_CONTEXT_LEN);
        prop_assert!(MutationContext::new(exact_max.clone(), "t", "s").is_ok());

        let overlong = "a".repeat(MAX_CONTEXT_LEN + extra_len);
        prop_assert!(matches!(
            MutationContext::new(overlong, "t", "s"),
            Err(RegistryStateError::InvalidContext {
                field: "principal",
                ..
            })
        ), "expected the asserted registry error variant");
        prop_assert!(matches!(
            MutationContext::new("", "t", "s"),
            Err(RegistryStateError::InvalidContext {
                field: "principal",
                ..
            })
        ), "expected the asserted registry error variant");

        let with_bad = format!("ok{bad_char}end");
        prop_assert!(matches!(
            MutationContext::new("p", with_bad.clone(), "s"),
            Err(RegistryStateError::InvalidContext {
                field: "tenant_scope",
                ..
            })
        ), "expected the asserted registry error variant");
        prop_assert!(matches!(
            MutationContext::new("p", "t", with_bad),
            Err(RegistryStateError::InvalidContext {
                field: "authorization_scope",
                ..
            })
        ), "expected the asserted registry error variant");
    }

    #[test]
    fn lease_record_liveness_and_remaining_ttl_ms_overflow_bounds(
        expires_at in any::<u64>(),
        now in any::<u64>(),
    ) {
        let lease = LeaseRecord { expires_at };
        prop_assert_eq!(lease.is_live(now), now < expires_at);

        let expected_ttl_ms = expires_at.saturating_sub(now).checked_mul(1_000);
        prop_assert_eq!(lease.remaining_ttl_ms(now), expected_ttl_ms);

        if now >= expires_at {
            prop_assert!(!lease.is_live(now));
            prop_assert_eq!(lease.remaining_ttl_ms(now), Some(0));
        }
    }

    #[test]
    fn authorization_precedes_generation_and_failed_mutations_are_atomic(
        name in ns_name_strategy(),
        core in core_kind_strategy(),
        wrong_gen in 2u64..=100,
    ) {
        let mut state = RegistryState::new(RegistryId::server("srv-alpha").map_err(map_ns_err)?);
        let auth = AdminScopeAuthorizer::new("admin-scope");
        let ok_ctx = MutationContext::new("alice", "tenant-1", "admin-scope")
            .map_err(map_state_err)?;
        let bad_ctx = MutationContext::new("mallory", "tenant-1", "viewer-scope")
            .map_err(map_state_err)?;

        let initial_def = make_definition(name, core, "files", 1, "redb").map_err(map_ns_err)?;
        let gen1 = state
            .create(&auth, &ok_ctx, 0, initial_def.clone())
            .map_err(map_state_err)?;
        prop_assert_eq!(gen1, 1);

        let snapshot = state.clone();

        // Unauthorized caller with wrong generation still gets Unauthorized first.
        let unauth_err = state.update(&auth, &bad_ctx, wrong_gen, initial_def.clone());
        prop_assert!(matches!(
            unauth_err,
            Err(RegistryStateError::Unauthorized {
                mutation: MutationKind::Update,
                ..
            })
        ), "expected the asserted registry error variant");
        prop_assert_eq!(&state, &snapshot);

        // Authorized caller with stale/future generation gets GenerationConflict.
        let gen_err = state.update(&auth, &ok_ctx, wrong_gen, initial_def);
        prop_assert_eq!(
            gen_err,
            Err(RegistryStateError::GenerationConflict {
                expected: wrong_gen,
                actual: 1,
            })
        );
        prop_assert_eq!(&state, &snapshot);

        // Core change is rejected atomically.
        let other_core = match core {
            CoreKind::Content => CoreKind::Array,
            CoreKind::Array => CoreKind::Content,
        };
        let bad_core_def =
            make_definition(name, other_core, "files", 2, "redb").map_err(map_ns_err)?;
        prop_assert!(matches!(
            state.update(&auth, &ok_ctx, 1, bad_core_def),
            Err(RegistryStateError::CoreChange { .. })
        ), "expected the asserted registry error variant");
        prop_assert_eq!(&state, &snapshot);

        // Store profile change is rejected atomically.
        let bad_profile_def =
            make_definition(name, core, "files", 2, "turso").map_err(map_ns_err)?;
        prop_assert!(matches!(
            state.update(&auth, &ok_ctx, 1, bad_profile_def),
            Err(RegistryStateError::StoreProfileChange { .. })
        ), "expected the asserted registry error variant");
        prop_assert_eq!(&state, &snapshot);
    }

    #[test]
    fn lease_lifecycle_grant_renew_expire_regrant_and_overflow_rejection(
        name in ns_name_strategy(),
        start_now in 0u64..=10_000,
        term1 in 1u64..=5_000,
        term2 in 1u64..=5_000,
        early_offset in 0u64..=4_999,
    ) {
        let mut state = RegistryState::new(RegistryId::handle("hdl-beta").map_err(map_ns_err)?);
        let auth = AdminScopeAuthorizer::new("admin");
        let ctx = MutationContext::new("op", "t1", "admin").map_err(map_state_err)?;
        let def = make_definition(name, CoreKind::Content, "notes", 1, "redb")
            .map_err(map_ns_err)?;
        let ns = def.namespace.clone();

        let g1 = state.create(&auth, &ctx, 0, def).map_err(map_state_err)?;
        prop_assert_eq!(state.lease(&ns), None);
        prop_assert!(state.is_live(&ns, start_now));

        // Zero term and u64 overflow are rejected without mutating state.
        prop_assert!(matches!(
            state.grant_lease(&auth, &ctx, g1, &ns, start_now, 0),
            Err(RegistryStateError::Invalid {
                field: "lease_term",
                ..
            })
        ), "expected the asserted registry error variant");
        prop_assert!(matches!(
            state.grant_lease(&auth, &ctx, g1, &ns, u64::MAX, 1),
            Err(RegistryStateError::Invalid {
                field: "lease_term",
                ..
            })
        ), "expected the asserted registry error variant");
        prop_assert!(matches!(
            state.renew_lease(&auth, &ctx, g1, &ns, start_now, term1),
            Err(RegistryStateError::NoLease { .. })
        ), "expected the asserted registry error variant");

        // Grant initial lease.
        let g2 = state
            .grant_lease(&auth, &ctx, g1, &ns, start_now, term1)
            .map_err(map_state_err)?;
        let exp1 = start_now + term1;
        prop_assert_eq!(state.lease(&ns), Some(LeaseRecord { expires_at: exp1 }));
        prop_assert!(state.is_live(&ns, start_now));
        prop_assert!(state.resolve_live(&ns, start_now).is_ok());

        // Re-granting while live is rejected.
        prop_assert_eq!(
            state.grant_lease(&auth, &ctx, g2, &ns, start_now, term2),
            Err(RegistryStateError::LeaseLive {
                namespace: ns.clone(),
                expires_at: exp1,
            })
        );

        // Renewing early extends from exp1, not from renew_now.
        let renew_now = start_now + (early_offset % term1);
        let g3 = state
            .renew_lease(&auth, &ctx, g2, &ns, renew_now, term2)
            .map_err(map_state_err)?;
        let exp2 = exp1 + term2;
        prop_assert_eq!(state.lease(&ns), Some(LeaseRecord { expires_at: exp2 }));

        // At expiry boundary (now == exp2), directory reads hide the entry,
        // generation reads still see it, and renewal fails with LeaseExpired.
        prop_assert!(!state.is_live(&ns, exp2));
        prop_assert!(state.resolve(&ns).is_ok());
        prop_assert_eq!(
            state.resolve_live(&ns, exp2),
            Err(RegistryStateError::LeaseExpired {
                namespace: ns.clone(),
                expires_at: exp2,
                now: exp2,
            })
        );
        prop_assert_eq!(state.live_definitions(exp2).count(), 0);
        prop_assert!(matches!(
            state.renew_lease(&auth, &ctx, g3, &ns, exp2, 10),
            Err(RegistryStateError::LeaseExpired { .. })
        ), "expected the asserted registry error variant");

        // Granting after expiry succeeds with a fresh term from exp2.
        let g4 = state
            .grant_lease(&auth, &ctx, g3, &ns, exp2, term1)
            .map_err(map_state_err)?;
        prop_assert_eq!(
            state.lease(&ns),
            Some(LeaseRecord {
                expires_at: exp2 + term1,
            })
        );
        prop_assert!(state.is_live(&ns, exp2));

        // Revoking clears both the definition and its lease.
        let g5 = state.revoke(&auth, &ctx, g4, &ns).map_err(map_state_err)?;
        prop_assert_eq!(g5, 5);
        prop_assert_eq!(state.lease(&ns), None);
        prop_assert!(state.resolve(&ns).is_err());
    }

    #[test]
    fn canonical_cbor_roundtrip_and_version_field_rejection(
        use_server_id in any::<bool>(),
        schema_v1 in 1u64..=10,
        schema_v2 in 11u64..=20,
        lease_term in 1u64..=3600,
        bad_version in prop_oneof![Just(0u64), 3u64..=100u64],
    ) {
        let reg_id = if use_server_id {
            RegistryId::server("srv-roundtrip").map_err(map_ns_err)?
        } else {
            RegistryId::handle("hdl-roundtrip").map_err(map_ns_err)?
        };
        let mut state = RegistryState::new(reg_id);
        let auth = AdminScopeAuthorizer::new("admin");
        let ctx = MutationContext::new("op", "t1", "admin").map_err(map_state_err)?;

        let def1 = make_definition("docs", CoreKind::Content, "files", schema_v1, "redb")
            .map_err(map_ns_err)?;
        let ns = def1.namespace.clone();
        let g1 = state.create(&auth, &ctx, 0, def1).map_err(map_state_err)?;

        let def2 = make_definition("docs", CoreKind::Content, "files", schema_v2, "redb")
            .map_err(map_ns_err)?;
        let g2 = state.update(&auth, &ctx, g1, def2).map_err(map_state_err)?;
        let g3 = state
            .grant_lease(&auth, &ctx, g2, &ns, 100, lease_term)
            .map_err(map_state_err)?;
        prop_assert_eq!(g3, 3);
        prop_assert_eq!(state.audit_log().len(), 3);

        let bytes = state.encode().map_err(map_state_err)?;
        let decoded = RegistryState::decode(&bytes).map_err(map_state_err)?;
        prop_assert_eq!(&decoded, &state);
        prop_assert_eq!(decoded.encode().map_err(map_state_err)?, bytes);

        // Unsupported version is rejected.
        let mut bad_ver_val = state.to_value();
        if let Value::Map(entries) = &mut bad_ver_val {
            for (k, v) in entries.iter_mut() {
                if *k == Value::Text("v".to_owned()) {
                    *v = Value::UInt(bad_version);
                }
            }
        }
        prop_assert_eq!(
            RegistryState::from_value(&bad_ver_val),
            Err(RegistryStateError::UnsupportedVersion {
                version: bad_version,
            })
        );

        // Unknown top-level field is rejected.
        let mut extra_field_val = state.to_value();
        if let Value::Map(entries) = &mut extra_field_val {
            entries.push((
                Value::Text("unexpected_extra".to_owned()),
                Value::UInt(STATE_VERSION),
            ));
        }
        prop_assert_eq!(
            RegistryState::from_value(&extra_field_val),
            Err(RegistryStateError::UnknownField {
                field: "unexpected_extra".to_owned(),
            })
        );
    }

    #[test]
    fn resolution_cache_validates_same_generation_and_invalidates_after_mutation(
        name in ns_name_strategy(),
        v1 in 1u64..=10,
        v2 in 11u64..=20,
    ) {
        let mut state = RegistryState::new(RegistryId::server("srv-cache").map_err(map_ns_err)?);
        let auth = AdminScopeAuthorizer::new("admin");
        let ctx = MutationContext::new("op", "t1", "admin").map_err(map_state_err)?;

        let def1 = make_definition(name, CoreKind::Content, "files", v1, "redb")
            .map_err(map_ns_err)?;
        let ns = def1.namespace.clone();
        let g1 = state.create(&auth, &ctx, 0, def1).map_err(map_state_err)?;

        let authority = ServerAuthority::parse("EXAMPLE.TEST")
            .map_err(|err| TestCaseError::fail(format!("unexpected authority error: {err:?}")))?;
        let mut cache = ResolutionCache::new();
        prop_assert!(cache.is_empty());

        let first = cache
            .resolve(&state, authority.clone(), &ns)
            .map_err(map_state_err)?;
        prop_assert_eq!(first.registry_generation(), g1);
        prop_assert_eq!(first.schema_version(), v1);
        prop_assert_eq!(cache.len(), 1);
        prop_assert!(cache.validate(&state, &first).is_ok());

        // Mutate the namespace so generation advances.
        let def2 = make_definition(name, CoreKind::Content, "files", v2, "redb")
            .map_err(map_ns_err)?;
        let g2 = state.update(&auth, &ctx, g1, def2).map_err(map_state_err)?;

        prop_assert_eq!(
            cache.validate(&state, &first),
            Err(RegistryStateError::GenerationConflict {
                expected: g1,
                actual: g2,
            })
        );

        // Resolving through the cache refreshes the entry in place.
        let refreshed = cache
            .resolve(&state, authority.clone(), &ns)
            .map_err(map_state_err)?;
        prop_assert_eq!(refreshed.registry_generation(), g2);
        prop_assert_eq!(refreshed.schema_version(), v2);
        prop_assert_eq!(cache.len(), 1);

        // Revoking and calling invalidate_stale drops the stale entry.
        let _g3 = state.revoke(&auth, &ctx, g2, &ns).map_err(map_state_err)?;
        let dropped = cache.invalidate_stale(&state);
        prop_assert_eq!(dropped, 1);
        prop_assert!(cache.is_empty());
        prop_assert!(cache.get(&authority, &ns).is_none());
    }
}
