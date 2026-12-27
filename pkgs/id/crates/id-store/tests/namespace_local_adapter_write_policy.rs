//! Lifecycle oracle for registered write-policy enforcement at
//! local adapters (IDEA-0009, issue #22060, checklist item 3).
//!
//! Oracle: a write through a local adapter whose profile has not
//! declared that it can enforce the write policy registered for the
//! namespace is refused with a typed error before any side effect —
//! the registry state's bytes, generation and definitions are
//! exactly as they were — while the same write through a local
//! adapter that declares enforcement of that policy succeeds. A
//! declaration for a different policy does not cover this one, and
//! a hosted adapter is outside the local-adapter rule.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::namespace_definition::{
    CoreKind, NamespaceDefinition, NamespaceId, RegistryId, Token,
};
use id_core::port::{PortError, PortKind};
use id_store::namespace_registry::{AdminScopeAuthorizer, MutationContext, RegistryState};
use id_store::port_adapter::{StoreProfile, redb_profile, turso_profile};

fn definition(name: &str, handler: &str, write_policy: &str) -> NamespaceDefinition {
    NamespaceDefinition {
        namespace: NamespaceId::new(name).unwrap(),
        core: CoreKind::Content,
        handler: Token::new("handler", handler).unwrap(),
        encoding_profile: Token::new("encoding", "text").unwrap(),
        read_policy: Token::new("read", "anyone").unwrap(),
        write_policy: Token::new("write", write_policy).unwrap(),
        shorthand_policy: Token::new("shorthand", "none").unwrap(),
        schema_version: 1,
        store_profile: Token::new("store_profile", "redb").unwrap(),
    }
}

fn context() -> MutationContext {
    MutationContext::new("operator", "tenant-a", "registry-admin").unwrap()
}

fn authorizer() -> AdminScopeAuthorizer {
    AdminScopeAuthorizer::new("registry-admin")
}

/// One write through a local adapter, in the only order the rule
/// allows: the adapter's write-policy check runs first, and the
/// registry mutation runs only when the check passes — a refusal
/// therefore lands before any side effect.
fn write_through_local_adapter(
    state: &mut RegistryState,
    profile: &StoreProfile,
    expected_generation: u64,
    definition: NamespaceDefinition,
) -> Result<u64, PortError> {
    profile.check_write_policy(definition.write_policy.as_str())?;
    // The check passed, so the registry update itself must succeed:
    // `unwrap` panicking on any other failure is the test failing
    // loudly, exactly as it should.
    Ok(state
        .update(
            &authorizer(),
            &context(),
            expected_generation,
            definition,
        )
        .unwrap())
}

fn state_with_docs() -> RegistryState {
    let mut state = RegistryState::new(RegistryId::server("srv-a").unwrap());
    state
        .create(
            &authorizer(),
            &context(),
            0,
            definition("docs", "files", "owner"),
        )
        .unwrap();
    state
}

#[test]
fn non_enforcing_local_adapter_is_refused_before_any_side_effect() {
    let mut state = state_with_docs();
    let before = state.encode().unwrap();
    let profile = redb_profile();
    assert!(profile.is_local());
    assert!(!profile.enforces_write_policy("owner"));

    let refused = write_through_local_adapter(
        &mut state,
        &profile,
        1,
        definition("docs", "wiki", "owner"),
    );

    assert_eq!(
        refused,
        Err(PortError::UnenforceableWritePolicy {
            policy: "owner".to_string(),
            port: PortKind::RecordStore,
        })
    );
    // The refusal changed nothing: same bytes, same generation,
    // same definition on record.
    assert_eq!(state.encode().unwrap(), before);
    assert_eq!(state.generation(), 1);
    let name = NamespaceId::new("docs").unwrap();
    assert_eq!(state.resolve(&name).unwrap().handler.as_str(), "files");
}

#[test]
fn enforcing_local_adapter_write_succeeds() {
    let mut state = state_with_docs();
    let profile = redb_profile().with_enforced_write_policies(["owner"]);
    assert!(profile.enforces_write_policy("owner"));
    assert_eq!(profile.enforced_write_policies(), ["owner"]);

    let generation = write_through_local_adapter(
        &mut state,
        &profile,
        1,
        definition("docs", "wiki", "owner"),
    )
    .unwrap();

    assert_eq!(generation, 2);
    let name = NamespaceId::new("docs").unwrap();
    let resolved = state.resolve(&name).unwrap();
    assert_eq!(resolved.handler.as_str(), "wiki");
    assert_eq!(resolved.write_policy.as_str(), "owner");
}

#[test]
fn a_declaration_for_another_policy_does_not_cover_this_one() {
    let mut state = state_with_docs();
    let before = state.encode().unwrap();
    let profile = redb_profile().with_enforced_write_policies(["admin-only"]);

    let refused = write_through_local_adapter(
        &mut state,
        &profile,
        1,
        definition("docs", "wiki", "owner"),
    );

    assert_eq!(
        refused,
        Err(PortError::UnenforceableWritePolicy {
            policy: "owner".to_string(),
            port: PortKind::RecordStore,
        })
    );
    assert_eq!(state.encode().unwrap(), before);
}

#[test]
fn hosted_adapter_is_outside_the_local_adapter_rule() {
    let profile = turso_profile();
    assert!(!profile.is_local());
    // The rule binds the local process's own write path; a hosted
    // adapter's enforcement is the hosted service's contract.
    assert_eq!(profile.check_write_policy("owner"), Ok(()));
    // The committed local profile declares no enforcement until a
    // deployment states it explicitly.
    assert_eq!(
        redb_profile().check_write_policy("owner"),
        Err(PortError::UnenforceableWritePolicy {
            policy: "owner".to_string(),
            port: PortKind::RecordStore,
        })
    );
}
