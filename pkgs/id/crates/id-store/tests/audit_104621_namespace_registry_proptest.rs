//! Property-based audit tests for `id_store::namespace_registry` (slice 104621).
//!
//! Validates authorization-before-generation fail-closed ordering, CoreKind
//! immutability on update, lease grant/renew/expiry/overflow arithmetic bounds,
//! revoke lease cleanup, and canonical CBOR encode/decode state equivalence.
//!
//! Refs #9083, #9116, #10257, #18841, #18871, #22060, #4405, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::namespace_definition::{
    CoreKind, NamespaceDefinition, NamespaceId, RegistryId, Token,
};
use id_store::namespace_registry::{
    AdminScopeAuthorizer, LeaseRecord, MutationContext, MutationKind, RegistryState,
    RegistryStateError,
};
use proptest::prelude::*;

const ADMIN_SCOPE: &str = "ns-admin-104621";

fn make_def(name: &str, core: CoreKind, schema_version: u64) -> NamespaceDefinition {
    NamespaceDefinition {
        namespace: NamespaceId::new(name).unwrap(),
        core,
        handler: Token::new("handler", "default-handler").unwrap(),
        encoding_profile: Token::new("encoding", "cbor").unwrap(),
        read_policy: Token::new("read", "anyone").unwrap(),
        write_policy: Token::new("write", "owner").unwrap(),
        shorthand_policy: Token::new("shorthand", "none").unwrap(),
        schema_version,
        // "local" is not a known store profile: id-core's
        // KNOWN_STORE_PROFILES (namespace_definition.rs) is exactly
        // ["indexeddb", "redb", "turso-libsql-http"], and create
        // rejects any other profile with UnknownStoreProfile.
        store_profile: Token::new("store_profile", "redb").unwrap(),
    }
}

fn admin_ctx() -> MutationContext {
    MutationContext::new("op-104621", "tenant-104621", ADMIN_SCOPE).unwrap()
}

fn non_admin_ctx() -> MutationContext {
    MutationContext::new("guest-104621", "tenant-104621", "read-only").unwrap()
}

proptest! {
    #[test]
    fn unauthorized_caller_never_learns_generation_and_leaves_state_unchanged(
        ns_name in "[a-z][a-z0-9-]{2,10}",
        wrong_gen in 1u64..=100u64,
    ) {
        let reg_id = RegistryId::server("reg-104621").unwrap();
        let mut state = RegistryState::new(reg_id);
        let auth = AdminScopeAuthorizer::new(ADMIN_SCOPE);
        let def = make_def(&ns_name, CoreKind::Content, 1);

        let before = state.clone();
        // Unauthorized caller with a wrong expected_generation must receive
        // Unauthorized (not GenerationConflict).
        let err = state
            .create(&auth, &non_admin_ctx(), wrong_gen, def)
            .unwrap_err();
        prop_assert!(matches!(
            err,
            RegistryStateError::Unauthorized {
                mutation: MutationKind::Create,
                ..
            }
        ), "expected Unauthorized for a non-admin create");
        prop_assert_eq!(state, before);
    }

    #[test]
    fn lease_lifecycle_overflow_bounds_and_cbor_roundtrip(
        ns_name in "[a-z][a-z0-9-]{2,10}",
        now in 1_000u64..=10_000_000u64,
        term1 in 1u64..=10_000u64,
        term2 in 1u64..=10_000u64,
        early_delta in 0u64..=5_000u64,
    ) {
        let reg_id = RegistryId::server("reg-lease-104621").unwrap();
        let mut state = RegistryState::new(reg_id);
        let auth = AdminScopeAuthorizer::new(ADMIN_SCOPE);
        let ctx = admin_ctx();
        let ns_id = NamespaceId::new(&ns_name).unwrap();

        // Create at gen 0 -> gen 1.
        let g1 = state
            .create(&auth, &ctx, 0, make_def(&ns_name, CoreKind::Content, 1))
            .unwrap();
        prop_assert_eq!(g1, 1);

        // Update attempting CoreKind change must fail with CoreChange and keep state intact.
        let core_err = state
            .update(&auth, &ctx, g1, make_def(&ns_name, CoreKind::Array, 2))
            .unwrap_err();
        prop_assert!(matches!(core_err, RegistryStateError::CoreChange { .. }), "expected CoreChange");
        prop_assert_eq!(state.generation(), 1);

        // Renew before any lease exists fails with NoLease.
        prop_assert!(matches!(
            state.renew_lease(&auth, &ctx, g1, &ns_id, now, term1),
            Err(RegistryStateError::NoLease { .. })
        ), "expected NoLease");

        // Zero-term and overflowing grant_lease fail closed.
        prop_assert!(matches!(
            state.grant_lease(&auth, &ctx, g1, &ns_id, now, 0),
            Err(RegistryStateError::Invalid { field: "lease_term", .. })
        ), "expected Invalid lease_term for a zero term");
        prop_assert!(matches!(
            state.grant_lease(&auth, &ctx, g1, &ns_id, u64::MAX, 1),
            Err(RegistryStateError::Invalid { field: "lease_term", .. })
        ), "expected Invalid lease_term on overflow");

        // Grant initial lease -> expires_at == now + term1.
        let g2 = state
            .grant_lease(&auth, &ctx, g1, &ns_id, now, term1)
            .unwrap();
        prop_assert_eq!(g2, 2);
        let exp1 = now + term1;
        prop_assert_eq!(state.lease(&ns_id), Some(LeaseRecord { expires_at: exp1 }));
        prop_assert!(state.is_live(&ns_id, now));
        prop_assert!(state.resolve_live(&ns_id, now).is_ok());
        prop_assert!(!state.is_live(&ns_id, exp1));
        prop_assert!(matches!(
            state.resolve_live(&ns_id, exp1),
            Err(RegistryStateError::LeaseExpired { .. })
        ), "expected LeaseExpired");

        // Second grant while live fails with LeaseLive.
        prop_assert!(matches!(
            state.grant_lease(&auth, &ctx, g2, &ns_id, now, term2),
            Err(RegistryStateError::LeaseLive { .. })
        ), "expected LeaseLive");

        // Early renewal extends from exp1 (not from renew_time).
        let renew_time = now + (early_delta % term1);
        let g3 = state
            .renew_lease(&auth, &ctx, g2, &ns_id, renew_time, term2)
            .unwrap();
        prop_assert_eq!(g3, 3);
        let exp2 = exp1 + term2;
        prop_assert_eq!(state.lease(&ns_id), Some(LeaseRecord { expires_at: exp2 }));
        prop_assert_eq!(
            LeaseRecord { expires_at: exp2 }.remaining_ttl_ms(exp2),
            Some(0)
        );
        prop_assert_eq!(
            LeaseRecord { expires_at: u64::MAX }.remaining_ttl_ms(0),
            None
        );

        // Canonical CBOR encode/decode round-trip preserves full state.
        let encoded = state.encode().unwrap();
        let decoded = RegistryState::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &state);

        // Revoke removes both definition and lease, and survives CBOR round-trip.
        let g4 = state.revoke(&auth, &ctx, g3, &ns_id).unwrap();
        prop_assert_eq!(g4, 4);
        prop_assert_eq!(state.lease(&ns_id), None);
        prop_assert!(!state.is_live(&ns_id, now));
        prop_assert_eq!(state.audit_log().len(), 4);
        let encoded_after = state.encode().unwrap();
        prop_assert_eq!(RegistryState::decode(&encoded_after).unwrap(), state);
    }
}
