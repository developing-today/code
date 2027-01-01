//! Defensive offline-replay verification tests for `id_store::namespace_registry`.
//!
//! Verifies authorization-first ordering, optimistic generation fencing against
//! stale/future replays, immutable core and store-profile bindings, logical-clock
//! lease expiry boundaries and overflow guards, generation-fenced and
//! cross-registry-isolated `ResolutionCache` validation, canonical CBOR
//! determinism and legacy v1 compatibility, and malformed/tampered CBOR rejection.

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::id_namespace::ServerAuthority;
use id_core::namespace_definition::{
    CoreKind, NamespaceDefinition, NamespaceId, RegistryId, Token,
};
use id_store::namespace_registry::{
    AdminScopeAuthorizer, LEGACY_STATE_VERSION, LeaseRecord, MAX_CONTEXT_LEN, MutationContext,
    MutationKind, RegistryState, RegistryStateError, ResolutionCache, STATE_VERSION,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const ADMIN_SCOPE: &str = "registry-admin";

fn definition(
    name: &str,
    core: CoreKind,
    schema_version: u64,
    store_profile: &str,
) -> Result<NamespaceDefinition, Box<dyn std::error::Error>> {
    Ok(NamespaceDefinition {
        namespace: NamespaceId::new(name)?,
        core,
        handler: Token::new("handler", "notes")?,
        encoding_profile: Token::new("encoding", "text")?,
        read_policy: Token::new("read", "anyone")?,
        write_policy: Token::new("write", "owner")?,
        shorthand_policy: Token::new("shorthand", "none")?,
        schema_version,
        store_profile: Token::new("store_profile", store_profile)?,
    })
}

fn admin_ctx() -> Result<MutationContext, Box<dyn std::error::Error>> {
    Ok(MutationContext::new("operator-a", "tenant-a", ADMIN_SCOPE)?)
}

fn unauth_ctx() -> Result<MutationContext, Box<dyn std::error::Error>> {
    Ok(MutationContext::new(
        "stranger",
        "tenant-a",
        "registry-read",
    )?)
}

fn auth() -> AdminScopeAuthorizer {
    AdminScopeAuthorizer::new(ADMIN_SCOPE)
}

fn cbor_text(s: &str) -> Value {
    Value::Text(s.to_owned())
}

fn sort_cbor_map(entries: &mut [(Value, Value)]) {
    entries.sort_by_cached_key(|(k, _)| encode_canonical(k).unwrap_or_default());
}

#[test]
fn unauthorized_replay_fails_before_generation_check_and_mutates_nothing() -> TestResult {
    let mut state = RegistryState::new(RegistryId::server("node-1")?);
    let ns = NamespaceId::new("worlds")?;
    let gen1 = state.create(
        &auth(),
        &admin_ctx()?,
        0,
        definition("worlds", CoreKind::Content, 1, "redb")?,
    )?;
    assert_eq!(gen1, 1);
    let snapshot_bytes = state.encode()?;

    // Deliberately pass a bogus expected_generation (999): authorization must
    // still fail first with Unauthorized (never GenerationConflict).
    let unauth = unauth_ctx()?;
    let create_res = state.create(
        &auth(),
        &unauth,
        999,
        definition("other", CoreKind::Content, 1, "redb")?,
    );
    assert!(matches!(
        create_res,
        Err(RegistryStateError::Unauthorized {
            mutation: MutationKind::Create,
            ..
        })
    ));

    let update_res = state.update(
        &auth(),
        &unauth,
        999,
        definition("worlds", CoreKind::Content, 2, "redb")?,
    );
    assert!(matches!(
        update_res,
        Err(RegistryStateError::Unauthorized {
            mutation: MutationKind::Update,
            ..
        })
    ));

    let revoke_res = state.revoke(&auth(), &unauth, 999, &ns);
    assert!(matches!(
        revoke_res,
        Err(RegistryStateError::Unauthorized {
            mutation: MutationKind::Revoke,
            ..
        })
    ));

    let lease_res = state.grant_lease(&auth(), &unauth, 999, &ns, 100, 60);
    assert!(matches!(
        lease_res,
        Err(RegistryStateError::Unauthorized {
            mutation: MutationKind::Lease,
            ..
        })
    ));

    let renew_res = state.renew_lease(&auth(), &unauth, 999, &ns, 110, 60);
    assert!(matches!(
        renew_res,
        Err(RegistryStateError::Unauthorized {
            mutation: MutationKind::Renew,
            ..
        })
    ));

    assert_eq!(state.generation(), 1);
    assert_eq!(state.audit_log().len(), 1);
    assert_eq!(state.encode()?, snapshot_bytes);
    Ok(())
}

#[test]
fn stale_and_future_generation_replays_reject_without_side_effects() -> TestResult {
    let mut state = RegistryState::new(RegistryId::server("node-2")?);
    let ns = NamespaceId::new("notes")?;
    let g1 = state.create(
        &auth(),
        &admin_ctx()?,
        0,
        definition("notes", CoreKind::Content, 1, "redb")?,
    )?;
    let g2 = state.update(
        &auth(),
        &admin_ctx()?,
        g1,
        definition("notes", CoreKind::Content, 2, "redb")?,
    )?;
    assert_eq!(g2, 2);
    let before = state.encode()?;

    // Stale replays (expected 0 and expected 1) and future replay (expected 5).
    for stale_gen in [0_u64, 1_u64, 5_u64] {
        let res = state.update(
            &auth(),
            &admin_ctx()?,
            stale_gen,
            definition("notes", CoreKind::Content, 9, "redb")?,
        );
        assert_eq!(
            res,
            Err(RegistryStateError::GenerationConflict {
                expected: stale_gen,
                actual: 2,
            })
        );
    }

    let revoke_stale = state.revoke(&auth(), &admin_ctx()?, 1, &ns);
    assert_eq!(
        revoke_stale,
        Err(RegistryStateError::GenerationConflict {
            expected: 1,
            actual: 2,
        })
    );

    assert_eq!(state.generation(), 2);
    assert_eq!(state.resolve(&ns)?.schema_version, 2);
    assert_eq!(state.encode()?, before);
    Ok(())
}

#[test]
fn update_forbids_core_change_and_store_profile_change_without_stepping_generation() -> TestResult {
    let mut state = RegistryState::new(RegistryId::server("node-3")?);
    let ns = NamespaceId::new("notes")?;
    state.create(
        &auth(),
        &admin_ctx()?,
        0,
        definition("notes", CoreKind::Content, 1, "redb")?,
    )?;

    let core_err = state.update(
        &auth(),
        &admin_ctx()?,
        1,
        definition("notes", CoreKind::Array, 2, "redb")?,
    );
    assert!(matches!(
        core_err,
        Err(RegistryStateError::CoreChange {
            expected: CoreKind::Content,
            found: CoreKind::Array,
            ..
        })
    ));

    let profile_err = state.update(
        &auth(),
        &admin_ctx()?,
        1,
        definition("notes", CoreKind::Content, 2, "turso")?,
    );
    assert!(matches!(
        profile_err,
        Err(RegistryStateError::StoreProfileChange {
            ref expected,
            ref found,
            ..
        }) if expected == "redb" && found == "turso"
    ));

    assert_eq!(state.generation(), 1);
    assert_eq!(state.audit_log().len(), 1);
    assert_eq!(state.resolve(&ns)?.schema_version, 1);
    Ok(())
}

#[test]
fn lease_expiry_boundary_clock_skew_and_overflow_guards() -> TestResult {
    let mut state = RegistryState::new(RegistryId::server("node-4")?);
    let ns = NamespaceId::new("ephemeral")?;
    state.create(
        &auth(),
        &admin_ctx()?,
        0,
        definition("ephemeral", CoreKind::Content, 1, "redb")?,
    )?;

    // Zero term and overflowing term must be refused cleanly.
    assert!(matches!(
        state.grant_lease(&auth(), &admin_ctx()?, 1, &ns, 1_000, 0),
        Err(RegistryStateError::Invalid {
            field: "lease_term",
            ..
        })
    ));
    assert!(matches!(
        state.grant_lease(&auth(), &admin_ctx()?, 1, &ns, u64::MAX - 5, 10),
        Err(RegistryStateError::Invalid {
            field: "lease_term",
            ..
        })
    ));

    let g2 = state.grant_lease(&auth(), &admin_ctx()?, 1, &ns, 1_000, 60)?;
    assert_eq!(g2, 2);
    let lease = state.lease(&ns).ok_or("expected lease record")?;
    assert_eq!(lease.expires_at, 1_060);

    // Exact boundary: live at 1_059, expired at 1_060.
    assert!(lease.is_live(1_059));
    assert_eq!(lease.remaining_ttl_ms(1_059), Some(1_000));
    assert!(state.is_live(&ns, 1_059));
    assert!(state.resolve_live(&ns, 1_059).is_ok());

    assert!(!lease.is_live(1_060));
    assert_eq!(lease.remaining_ttl_ms(1_060), Some(0));
    assert!(!state.is_live(&ns, 1_060));
    assert_eq!(
        state.resolve_live(&ns, 1_060),
        Err(RegistryStateError::LeaseExpired {
            namespace: ns.clone(),
            expires_at: 1_060,
            now: 1_060,
        })
    );

    // Granting while live fails with LeaseLive; renewing at exact expiry fails with LeaseExpired.
    assert_eq!(
        state.grant_lease(&auth(), &admin_ctx()?, 2, &ns, 1_059, 60),
        Err(RegistryStateError::LeaseLive {
            namespace: ns.clone(),
            expires_at: 1_060,
        })
    );
    assert_eq!(
        state.renew_lease(&auth(), &admin_ctx()?, 2, &ns, 1_060, 60),
        Err(RegistryStateError::LeaseExpired {
            namespace: ns.clone(),
            expires_at: 1_060,
            now: 1_060,
        })
    );

    // Re-granting at exact expiry starts a fresh lease term.
    let g3 = state.grant_lease(&auth(), &admin_ctx()?, 2, &ns, 1_060, 30)?;
    assert_eq!(g3, 3);
    assert_eq!(state.lease(&ns), Some(LeaseRecord { expires_at: 1_090 }));

    // Millisecond conversion overflow returns None rather than wrapping.
    assert_eq!(
        LeaseRecord {
            expires_at: u64::MAX,
        }
        .remaining_ttl_ms(0),
        None
    );
    Ok(())
}

#[test]
fn renew_lease_extends_from_existing_expiry_not_now_and_revoke_clears_lease() -> TestResult {
    let mut state = RegistryState::new(RegistryId::server("node-5")?);
    let ns = NamespaceId::new("leased")?;
    state.create(
        &auth(),
        &admin_ctx()?,
        0,
        definition("leased", CoreKind::Content, 1, "redb")?,
    )?;

    // Renewing before any lease exists fails with NoLease.
    assert_eq!(
        state.renew_lease(&auth(), &admin_ctx()?, 1, &ns, 500, 100),
        Err(RegistryStateError::NoLease {
            namespace: ns.clone(),
        })
    );

    state.grant_lease(&auth(), &admin_ctx()?, 1, &ns, 500, 100)?;
    // Early renewal at now=510 must extend from expires_at=600 -> 700, not 510+100=610.
    state.renew_lease(&auth(), &admin_ctx()?, 2, &ns, 510, 100)?;
    assert_eq!(state.lease(&ns), Some(LeaseRecord { expires_at: 700 }));

    // Revoking clears both definition and lease; re-creating starts permanent.
    state.revoke(&auth(), &admin_ctx()?, 3, &ns)?;
    assert_eq!(state.lease(&ns), None);
    assert!(state.resolve(&ns).is_err());

    state.create(
        &auth(),
        &admin_ctx()?,
        4,
        definition("leased", CoreKind::Content, 1, "redb")?,
    )?;
    assert_eq!(state.lease(&ns), None);
    assert!(state.is_live(&ns, u64::MAX));
    Ok(())
}

#[test]
fn resolution_cache_fences_stale_generations_and_cross_registry_forgery() -> TestResult {
    let authority = ServerAuthority::parse("node-a.example:4433")?;
    let ns = NamespaceId::new("worlds")?;
    let mut state = RegistryState::new(RegistryId::server("amd-6")?);
    state.create(
        &auth(),
        &admin_ctx()?,
        0,
        definition("worlds", CoreKind::Content, 1, "redb")?,
    )?;

    let mut cache = ResolutionCache::new();
    let ctx_g1 = cache.resolve(&state, authority.clone(), &ns)?;
    assert_eq!(ctx_g1.registry_generation(), 1);
    assert_eq!(ctx_g1.schema_version(), 1);
    assert_eq!(cache.len(), 1);
    assert!(cache.validate(&state, &ctx_g1).is_ok());

    // Mutate to generation 2: old cached context must fail closed.
    state.update(
        &auth(),
        &admin_ctx()?,
        1,
        definition("worlds", CoreKind::Content, 2, "redb")?,
    )?;
    assert_eq!(
        cache.validate(&state, &ctx_g1),
        Err(RegistryStateError::GenerationConflict {
            expected: 1,
            actual: 2,
        })
    );
    assert_eq!(cache.invalidate_stale(&state), 1);
    assert!(cache.is_empty());

    let ctx_g2 = cache.resolve(&state, authority.clone(), &ns)?;
    assert_eq!(ctx_g2.registry_generation(), 2);
    assert_eq!(ctx_g2.schema_version(), 2);

    // Cross-registry context replay at the same generation must be rejected.
    let mut other = RegistryState::new(RegistryId::server("amd-7")?);
    other.create(
        &auth(),
        &admin_ctx()?,
        0,
        definition("worlds", CoreKind::Content, 1, "redb")?,
    )?;
    other.update(
        &auth(),
        &admin_ctx()?,
        1,
        definition("worlds", CoreKind::Content, 2, "redb")?,
    )?;
    assert!(matches!(
        cache.validate(&other, &ctx_g2),
        Err(RegistryStateError::Invalid {
            field: "resolution_context",
            ..
        })
    ));
    Ok(())
}

#[test]
fn cbor_encode_decode_roundtrip_is_deterministic_and_supports_legacy_v1() -> TestResult {
    let mut state = RegistryState::new(RegistryId::server("node-cbor")?);
    let ns = NamespaceId::new("catalog")?;
    state.create(
        &auth(),
        &admin_ctx()?,
        0,
        definition("catalog", CoreKind::Content, 1, "redb")?,
    )?;
    state.grant_lease(&auth(), &admin_ctx()?, 1, &ns, 100, 50)?;
    state.renew_lease(&auth(), &admin_ctx()?, 2, &ns, 120, 50)?;

    let bytes_a = state.encode()?;
    let bytes_b = state.encode()?;
    assert_eq!(
        bytes_a, bytes_b,
        "canonical CBOR encoding must be deterministic"
    );

    let decoded = RegistryState::decode(&bytes_a)?;
    assert_eq!(decoded, state);
    assert_eq!(decoded.lease(&ns), Some(LeaseRecord { expires_at: 200 }));

    // Construct a legacy v1 map (no `leases` field, `v = LEGACY_STATE_VERSION`).
    let Value::Map(entries) = state.to_value() else {
        return Err("expected CBOR map".into());
    };
    let mut v1_entries: Vec<(Value, Value)> = entries
        .into_iter()
        .filter(|(k, _)| *k != cbor_text("leases"))
        .map(|(k, v)| {
            if k == cbor_text("v") {
                (k, Value::UInt(LEGACY_STATE_VERSION))
            } else {
                (k, v)
            }
        })
        .collect();
    sort_cbor_map(&mut v1_entries);
    let v1_bytes = encode_canonical(&Value::Map(v1_entries))?;
    let v1_decoded = RegistryState::decode(&v1_bytes)?;
    assert_eq!(v1_decoded.generation(), state.generation());
    assert_eq!(
        v1_decoded.lease(&ns),
        None,
        "legacy v1 state must treat all registrations as permanent"
    );
    Ok(())
}

#[test]
fn cbor_decode_rejects_unknown_fields_bad_versions_orphan_and_duplicate_leases() -> TestResult {
    let mut state = RegistryState::new(RegistryId::server("node-tamper")?);
    let ns = NamespaceId::new("catalog")?;
    state.create(
        &auth(),
        &admin_ctx()?,
        0,
        definition("catalog", CoreKind::Content, 1, "redb")?,
    )?;
    let Value::Map(base_entries) = state.to_value() else {
        return Err("expected CBOR map".into());
    };

    // 1. Unknown top-level field.
    let mut extra = base_entries.clone();
    extra.push((cbor_text("unexpected"), Value::UInt(1)));
    sort_cbor_map(&mut extra);
    assert!(matches!(
        RegistryState::from_value(&Value::Map(extra)),
        Err(RegistryStateError::UnknownField { ref field }) if field == "unexpected"
    ));

    // 2. Unsupported state version.
    let mut bad_ver = base_entries.clone();
    for (k, v) in &mut bad_ver {
        if *k == cbor_text("v") {
            *v = Value::UInt(STATE_VERSION + 1);
        }
    }
    assert_eq!(
        RegistryState::from_value(&Value::Map(bad_ver)),
        Err(RegistryStateError::UnsupportedVersion {
            version: STATE_VERSION + 1,
        })
    );

    // 3. Orphan lease naming an undefined namespace.
    let mut orphan_lease = vec![
        (cbor_text("namespace"), cbor_text("ghost")),
        (cbor_text("expires_at"), Value::UInt(999)),
    ];
    sort_cbor_map(&mut orphan_lease);
    let mut with_orphan = base_entries.clone();
    for (k, v) in &mut with_orphan {
        if *k == cbor_text("leases") {
            *v = Value::Array(vec![Value::Map(orphan_lease.clone())]);
        }
    }
    assert!(matches!(
        RegistryState::from_value(&Value::Map(with_orphan)),
        Err(RegistryStateError::Invalid {
            field: "leases",
            ..
        })
    ));

    // 4. Duplicate lease for the same defined namespace.
    let mut dup_lease = vec![
        (cbor_text("namespace"), cbor_text(ns.as_str())),
        (cbor_text("expires_at"), Value::UInt(999)),
    ];
    sort_cbor_map(&mut dup_lease);
    let mut with_dup = base_entries;
    for (k, v) in &mut with_dup {
        if *k == cbor_text("leases") {
            *v = Value::Array(vec![
                Value::Map(dup_lease.clone()),
                Value::Map(dup_lease.clone()),
            ]);
        }
    }
    assert!(matches!(
        RegistryState::from_value(&Value::Map(with_dup)),
        Err(RegistryStateError::Invalid {
            field: "leases",
            ..
        })
    ));

    // 5. Truncated CBOR bytes must fail closed.
    let encoded = state.encode()?;
    assert!(RegistryState::decode(&encoded[..encoded.len() - 1]).is_err());
    Ok(())
}

#[test]
fn mutation_context_rejects_control_chars_empty_and_overlong_values() -> TestResult {
    let exact_max = "a".repeat(MAX_CONTEXT_LEN);
    let ok_ctx = MutationContext::new(exact_max.as_str(), "tenant-1", ADMIN_SCOPE)?;
    assert_eq!(ok_ctx.principal().len(), MAX_CONTEXT_LEN);

    let too_long = "a".repeat(MAX_CONTEXT_LEN + 1);
    for bad in [
        "",
        "has space",
        "line\nbreak",
        "tab\tchar",
        too_long.as_str(),
    ] {
        assert!(matches!(
            MutationContext::new(bad, "tenant-1", ADMIN_SCOPE),
            Err(RegistryStateError::InvalidContext {
                field: "principal",
                ..
            })
        ));
    }
    Ok(())
}
