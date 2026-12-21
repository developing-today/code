//! Lease tests for the versioned namespace registry state
//! (IDEA-0476, issue #18841).
//!
//! Oracle: **acceptance** — the #18841 acceptance sketch restated as
//! checks: a registration record carries a lease term and a renewal
//! path; expiry removes the entry from directory reads
//! (`resolve_live` / `live_definitions`); renewal extends the
//! entry's life. Time is a caller-supplied logical timestamp, so
//! every case is deterministic. The registry state machine's own
//! invariants (authorize, then expected generation, then apply;
//! a failed mutation changes nothing) are the second oracle, shared
//! with `namespace_registry_model.rs`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::namespace_definition::{
    CoreKind, NamespaceDefinition, NamespaceId, RegistryId, Token,
};
use id_store::namespace_registry::{
    AdminScopeAuthorizer, LeaseRecord, MutationContext, MutationKind, RegistryState,
    RegistryStateError,
};
use proptest::prelude::*;

const ADMIN_SCOPE: &str = "registry-admin";

fn definition(name: &str) -> NamespaceDefinition {
    NamespaceDefinition {
        namespace: NamespaceId::new(name).unwrap(),
        core: CoreKind::Content,
        handler: Token::new("handler", "notes").unwrap(),
        encoding_profile: Token::new("encoding", "text").unwrap(),
        read_policy: Token::new("read", "anyone").unwrap(),
        write_policy: Token::new("write", "owner").unwrap(),
        shorthand_policy: Token::new("shorthand", "none").unwrap(),
        schema_version: 1,
        store_profile: Token::new("store_profile", "redb").unwrap(),
    }
}

fn admin() -> MutationContext {
    MutationContext::new("operator", "tenant-a", ADMIN_SCOPE).unwrap()
}

fn reader() -> MutationContext {
    MutationContext::new("operator", "tenant-a", "registry-read").unwrap()
}

fn authorizer() -> AdminScopeAuthorizer {
    AdminScopeAuthorizer::new(ADMIN_SCOPE)
}

/// A state with one permanent registration, `worlds`, at
/// generation 1.
fn state_with_worlds() -> RegistryState {
    let mut state = RegistryState::new(RegistryId::server("amd-6").unwrap());
    state
        .create(&authorizer(), &admin(), 0, definition("worlds"))
        .unwrap();
    state
}

fn worlds() -> NamespaceId {
    NamespaceId::new("worlds").unwrap()
}

#[test]
fn granted_lease_bounds_directory_reads_to_its_term() {
    let mut state = state_with_worlds();
    let generation = state
        .grant_lease(&authorizer(), &admin(), 1, &worlds(), 1_000, 60)
        .unwrap();
    assert_eq!(generation, 2);
    assert_eq!(
        state.lease(&worlds()),
        Some(LeaseRecord { expires_at: 1_060 })
    );

    // Live for the whole term, absent from directory reads at and
    // after expiry — while the generation read still shows the
    // record until it is revoked or re-granted.
    assert!(state.resolve_live(&worlds(), 1_000).is_ok());
    assert!(state.resolve_live(&worlds(), 1_059).is_ok());
    assert_eq!(
        state.resolve_live(&worlds(), 1_060),
        Err(RegistryStateError::LeaseExpired {
            namespace: worlds(),
            expires_at: 1_060,
            now: 1_060,
        })
    );
    assert!(state.resolve(&worlds()).is_ok());
    assert_eq!(state.live_definitions(1_059).count(), 1);
    assert_eq!(state.live_definitions(1_060).count(), 0);
    assert!(state.is_live(&worlds(), 1_059));
    assert!(!state.is_live(&worlds(), 1_060));
}

#[test]
fn permanent_registration_never_expires() {
    let state = state_with_worlds();
    assert_eq!(state.lease(&worlds()), None);
    assert!(state.resolve_live(&worlds(), u64::MAX - 1).is_ok());
    assert_eq!(state.live_definitions(u64::MAX - 1).count(), 1);
}

#[test]
fn renewal_extends_from_the_current_expiry() {
    let mut state = state_with_worlds();
    state
        .grant_lease(&authorizer(), &admin(), 1, &worlds(), 1_000, 60)
        .unwrap();
    // Renewing early, at 1_010, extends the 1_060 expiry — it does
    // not restart the term at 1_010.
    state
        .renew_lease(&authorizer(), &admin(), 2, &worlds(), 1_010, 60)
        .unwrap();
    assert_eq!(
        state.lease(&worlds()),
        Some(LeaseRecord { expires_at: 1_120 })
    );
    assert!(state.resolve_live(&worlds(), 1_100).is_ok());
    assert_eq!(state.audit_log().len(), 3);
    assert_eq!(state.audit_log()[2].mutation, MutationKind::Renew);
}

#[test]
fn expired_lease_cannot_renew_but_can_be_regranted() {
    let mut state = state_with_worlds();
    state
        .grant_lease(&authorizer(), &admin(), 1, &worlds(), 1_000, 60)
        .unwrap();
    assert_eq!(
        state.renew_lease(&authorizer(), &admin(), 2, &worlds(), 1_060, 60),
        Err(RegistryStateError::LeaseExpired {
            namespace: worlds(),
            expires_at: 1_060,
            now: 1_060,
        })
    );
    // The failed renewal changed nothing.
    assert_eq!(state.generation(), 2);
    // A fresh grant starts a new term at `now`.
    state
        .grant_lease(&authorizer(), &admin(), 2, &worlds(), 2_000, 30)
        .unwrap();
    assert_eq!(
        state.lease(&worlds()),
        Some(LeaseRecord { expires_at: 2_030 })
    );
}

#[test]
fn grant_and_renew_refuse_the_wrong_lease_state() {
    let mut state = state_with_worlds();
    // Renew with no lease held.
    assert_eq!(
        state.renew_lease(&authorizer(), &admin(), 1, &worlds(), 1_000, 60),
        Err(RegistryStateError::NoLease {
            namespace: worlds()
        })
    );
    state
        .grant_lease(&authorizer(), &admin(), 1, &worlds(), 1_000, 60)
        .unwrap();
    // Grant over a live lease.
    assert_eq!(
        state.grant_lease(&authorizer(), &admin(), 2, &worlds(), 1_010, 60),
        Err(RegistryStateError::LeaseLive {
            namespace: worlds(),
            expires_at: 1_060,
        })
    );
    // A zero term is not a lease.
    let mut fresh = state_with_worlds();
    assert!(matches!(
        fresh.grant_lease(&authorizer(), &admin(), 1, &worlds(), 1_000, 0),
        Err(RegistryStateError::Invalid {
            field: "lease_term",
            ..
        })
    ));
    // Leasing an undefined name is the record's UnknownNamespace.
    assert!(matches!(
        fresh.grant_lease(
            &authorizer(),
            &admin(),
            1,
            &NamespaceId::new("missing").unwrap(),
            1_000,
            60
        ),
        Err(RegistryStateError::Record(_))
    ));
    assert_eq!(fresh.generation(), 1);
}

#[test]
fn lease_mutations_follow_the_state_machine_ordering() {
    let mut state = state_with_worlds();
    // Unauthorized first: the reader learns nothing, nothing moves.
    assert!(matches!(
        state.grant_lease(&authorizer(), &reader(), 1, &worlds(), 1_000, 60),
        Err(RegistryStateError::Unauthorized { .. })
    ));
    assert_eq!(state.generation(), 1);
    assert_eq!(state.lease(&worlds()), None);
    // Then the expected generation.
    assert_eq!(
        state.grant_lease(&authorizer(), &admin(), 7, &worlds(), 1_000, 60),
        Err(RegistryStateError::GenerationConflict {
            expected: 7,
            actual: 1
        })
    );
    // A successful grant is audited as a lease mutation.
    state
        .grant_lease(&authorizer(), &admin(), 1, &worlds(), 1_000, 60)
        .unwrap();
    assert_eq!(state.audit_log().len(), 2);
    assert_eq!(state.audit_log()[1].mutation, MutationKind::Lease);
}

#[test]
fn revoke_clears_the_lease() {
    let mut state = state_with_worlds();
    state
        .grant_lease(&authorizer(), &admin(), 1, &worlds(), 1_000, 60)
        .unwrap();
    state.revoke(&authorizer(), &admin(), 2, &worlds()).unwrap();
    assert_eq!(state.lease(&worlds()), None);
    // Re-created, the name starts permanent again.
    state
        .create(&authorizer(), &admin(), 3, definition("worlds"))
        .unwrap();
    assert_eq!(state.lease(&worlds()), None);
    assert!(state.resolve_live(&worlds(), u64::MAX - 1).is_ok());
}

#[test]
fn leases_survive_a_persistence_round_trip() {
    let mut state = state_with_worlds();
    state
        .grant_lease(&authorizer(), &admin(), 1, &worlds(), 1_000, 60)
        .unwrap();
    let bytes = state.encode().unwrap();
    let decoded = RegistryState::decode(&bytes).unwrap();
    assert_eq!(decoded, state);
    assert_eq!(
        decoded.lease(&worlds()),
        Some(LeaseRecord { expires_at: 1_060 })
    );
}

#[test]
fn lease_remaining_ttl_is_relative_and_safe_at_expiry() {
    let record = LeaseRecord { expires_at: 1_060 };
    assert_eq!(record.remaining_ttl_ms(1_000), Some(60_000));
    assert_eq!(record.remaining_ttl_ms(1_060), Some(0));
    assert_eq!(record.remaining_ttl_ms(u64::MAX), Some(0));
    assert_eq!(
        LeaseRecord {
            expires_at: u64::MAX
        }
        .remaining_ttl_ms(0),
        None
    );
}

proptest! {
    /// Oracle: for every pair of caller-clock seconds, the adapter returns
    /// exactly the nonnegative remaining duration in milliseconds, or None
    /// when that duration cannot be represented; it never exports expiry.
    #[test]
    fn lease_remaining_ttl_matches_relative_duration(expiry in any::<u64>(), now in any::<u64>()) {
        let remaining_seconds = expiry.saturating_sub(now);
        let expected = remaining_seconds.checked_mul(1_000);
        prop_assert_eq!(LeaseRecord { expires_at: expiry }.remaining_ttl_ms(now), expected);
    }
}

#[test]
fn version_one_states_decode_with_every_registration_permanent() {
    let state = state_with_worlds();
    // Re-encode the state's own value as a v1 map: drop `leases`,
    // set `v` to 1.
    let Value::Map(entries) = state.to_value() else {
        panic!("state value is not a map");
    };
    let legacy: Vec<(Value, Value)> = entries
        .into_iter()
        .filter(|(key, _)| *key != Value::Text("leases".to_owned()))
        .map(|(key, value)| {
            if key == Value::Text("v".to_owned()) {
                (key, Value::UInt(1))
            } else {
                (key, value)
            }
        })
        .collect();
    let bytes = encode_canonical(&Value::Map(legacy)).unwrap();
    let decoded = RegistryState::decode(&bytes).unwrap();
    assert_eq!(decoded.generation(), state.generation());
    assert_eq!(decoded.lease(&worlds()), None);
    assert!(decoded.resolve_live(&worlds(), u64::MAX - 1).is_ok());
}
