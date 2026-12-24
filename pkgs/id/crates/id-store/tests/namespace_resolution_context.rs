//! Lifecycle oracle for IDEA-0009 namespace resolution snapshots.
//!
//! Oracle: the returned owned context equals the complete resolution tuple,
//! remains unchanged after registry mutation, and is only produced for a
//! namespace currently defined in that registry.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_namespace::ServerAuthority;
use id_core::namespace_definition::{
    CoreKind, NamespaceDefinition, NamespaceId, RegistryId, Token,
};
use id_store::namespace_registry::{AdminScopeAuthorizer, MutationContext, RegistryState};

fn definition(name: &str, handler: &str, schema_version: u64) -> NamespaceDefinition {
    NamespaceDefinition {
        namespace: NamespaceId::new(name).unwrap(),
        core: CoreKind::Content,
        handler: Token::new("handler", handler).unwrap(),
        encoding_profile: Token::new("encoding", "text").unwrap(),
        read_policy: Token::new("read", "anyone").unwrap(),
        write_policy: Token::new("write", "owner").unwrap(),
        shorthand_policy: Token::new("shorthand", "none").unwrap(),
        schema_version,
        store_profile: Token::new("store_profile", "redb").unwrap(),
    }
}

fn add(state: &mut RegistryState, expected_generation: u64, def: NamespaceDefinition) {
    state
        .create(
            &AdminScopeAuthorizer::new("registry-admin"),
            &MutationContext::new("operator", "tenant-a", "registry-admin").unwrap(),
            expected_generation,
            def,
        )
        .unwrap();
}

fn authority(text: &str) -> ServerAuthority {
    ServerAuthority::parse(text).unwrap()
}

#[test]
fn context_equality_covers_every_resolution_dimension() {
    let mut base = RegistryState::new(RegistryId::server("srv-a").unwrap());
    add(&mut base, 0, definition("docs", "files", 1));
    add(&mut base, 1, definition("wiki", "files", 1));
    let name = NamespaceId::new("docs").unwrap();
    let original = base
        .resolve_context(authority("EXAMPLE.test"), &name)
        .unwrap();

    let other_authority = base.clone();
    assert_ne!(
        original,
        other_authority
            .resolve_context(authority("other.test"), &name)
            .unwrap()
    );

    let mut other_registry = RegistryState::new(RegistryId::handle("registry-b").unwrap());
    add(&mut other_registry, 0, definition("docs", "files", 1));
    add(&mut other_registry, 1, definition("wiki", "files", 1));
    assert_ne!(
        original,
        other_registry
            .resolve_context(authority("example.test"), &name)
            .unwrap()
    );

    assert_ne!(
        original,
        base.resolve_context(
            authority("example.test"),
            &NamespaceId::new("wiki").unwrap()
        )
        .unwrap()
    );

    let mut other_handler = RegistryState::new(RegistryId::server("srv-a").unwrap());
    add(&mut other_handler, 0, definition("docs", "wiki", 1));
    add(&mut other_handler, 1, definition("wiki", "files", 1));
    assert_ne!(
        original,
        other_handler
            .resolve_context(authority("example.test"), &name)
            .unwrap()
    );

    let mut other_schema = RegistryState::new(RegistryId::server("srv-a").unwrap());
    add(&mut other_schema, 0, definition("docs", "files", 2));
    add(&mut other_schema, 1, definition("wiki", "files", 1));
    assert_ne!(
        original,
        other_schema
            .resolve_context(authority("example.test"), &name)
            .unwrap()
    );

    let mut other_generation = base.clone();
    add(&mut other_generation, 2, definition("images", "files", 1));
    assert_ne!(
        original,
        other_generation
            .resolve_context(authority("example.test"), &name)
            .unwrap()
    );
}

#[test]
fn snapshot_is_immutable_and_missing_or_revoked_names_do_not_resolve() {
    let mut state = RegistryState::new(RegistryId::server("srv-a").unwrap());
    let name = NamespaceId::new("docs").unwrap();
    assert!(
        state
            .resolve_context(authority("example.test"), &name)
            .is_err()
    );
    add(&mut state, 0, definition("docs", "files", 1));

    let snapshot = state
        .resolve_context(authority("example.test"), &name)
        .unwrap();
    add(&mut state, 1, definition("wiki", "files", 1));
    assert_eq!(snapshot.registry_generation(), 1);
    assert_eq!(state.generation(), 2);

    state
        .revoke(
            &AdminScopeAuthorizer::new("registry-admin"),
            &MutationContext::new("operator", "tenant-a", "registry-admin").unwrap(),
            2,
            &name,
        )
        .unwrap();
    assert!(
        state
            .resolve_context(authority("example.test"), &name)
            .is_err()
    );
}

#[test]
fn expired_lease_does_not_change_resolve_context_lease_semantics() {
    let mut state = RegistryState::new(RegistryId::server("srv-a").unwrap());
    add(&mut state, 0, definition("docs", "files", 1));
    let name = NamespaceId::new("docs").unwrap();
    state
        .grant_lease(
            &AdminScopeAuthorizer::new("registry-admin"),
            &MutationContext::new("operator", "tenant-a", "registry-admin").unwrap(),
            1,
            &name,
            100,
            10,
        )
        .unwrap();
    // `resolve_context` snapshots a definition like `resolve`; time-aware
    // callers continue to use `resolve_live`, which refuses expired leases.
    assert!(
        state
            .resolve_context(authority("example.test"), &name)
            .is_ok()
    );
    assert!(state.resolve_live(&name, 110).is_err());
}

#[test]
fn rebinding_one_workspace_does_not_retarget_the_others_context() {
    let mut first = RegistryState::new(RegistryId::handle("workspace-a").unwrap());
    let mut second = RegistryState::new(RegistryId::handle("workspace-b").unwrap());
    add(&mut first, 0, definition("docs", "files", 1));
    add(&mut second, 0, definition("docs", "notes", 1));
    let name = NamespaceId::new("docs").unwrap();

    let before = first
        .resolve_context(authority("example.test"), &name)
        .unwrap();
    let other = second
        .resolve_context(authority("example.test"), &name)
        .unwrap();
    assert_eq!(before.namespace_id(), other.namespace_id());
    assert_ne!(before.registry_id(), other.registry_id());
    assert_eq!(before.handler().as_str(), "files");
    assert_eq!(other.handler().as_str(), "notes");

    first
        .update(
            &AdminScopeAuthorizer::new("registry-admin"),
            &MutationContext::new("operator", "tenant-a", "registry-admin").unwrap(),
            1,
            definition("docs", "wiki", 2),
        )
        .unwrap();
    let after = first
        .resolve_context(authority("example.test"), &name)
        .unwrap();
    assert_eq!(after.handler().as_str(), "wiki");
    assert_eq!(after.schema_version(), 2);
    assert_eq!(after.registry_generation(), 2);
    assert_eq!(before.registry_generation(), 1);
    assert_eq!(before.handler().as_str(), "files");
    assert_eq!(
        second
            .resolve_context(authority("example.test"), &name)
            .unwrap(),
        other
    );
}

#[test]
fn revoking_a_name_does_not_resolve_it_through_another_workspace() {
    let mut first = RegistryState::new(RegistryId::handle("workspace-a").unwrap());
    let mut second = RegistryState::new(RegistryId::handle("workspace-b").unwrap());
    add(&mut first, 0, definition("docs", "files", 1));
    add(&mut second, 0, definition("docs", "notes", 1));
    let name = NamespaceId::new("docs").unwrap();
    let old = first
        .resolve_context(authority("example.test"), &name)
        .unwrap();
    let other = second
        .resolve_context(authority("example.test"), &name)
        .unwrap();

    first
        .revoke(
            &AdminScopeAuthorizer::new("registry-admin"),
            &MutationContext::new("operator", "tenant-a", "registry-admin").unwrap(),
            1,
            &name,
        )
        .unwrap();

    assert_eq!(first.generation(), 2);
    assert!(
        first
            .resolve_context(authority("example.test"), &name)
            .is_err()
    );
    assert_eq!(old.registry_generation(), 1);
    assert_eq!(old.handler().as_str(), "files");
    assert_eq!(second.generation(), 1);
    assert_eq!(
        second
            .resolve_context(authority("example.test"), &name)
            .unwrap(),
        other
    );
}
