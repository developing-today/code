//! Lifecycle oracle for the IDEA-0009 resolution cache (issue #22060).
//!
//! Oracle: a cached resolution equals a fresh resolution and carries
//! authority, registry/namespace identity, handler/schema version and
//! registry generation; once the registry mutates, the stale-generation
//! context can no longer be validated or served, and the cache
//! re-resolves instead of reusing it.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_namespace::ServerAuthority;
use id_core::namespace_definition::{
    CoreKind, NamespaceDefinition, NamespaceId, RegistryId, Token,
};
use id_store::namespace_registry::{
    AdminScopeAuthorizer, MutationContext, RegistryState, RegistryStateError, ResolutionCache,
};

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

fn context() -> MutationContext {
    MutationContext::new("operator", "tenant-a", "registry-admin").unwrap()
}

fn authorizer() -> AdminScopeAuthorizer {
    AdminScopeAuthorizer::new("registry-admin")
}

fn add(state: &mut RegistryState, expected_generation: u64, def: NamespaceDefinition) {
    state
        .create(&authorizer(), &context(), expected_generation, def)
        .unwrap();
}

fn authority(text: &str) -> ServerAuthority {
    ServerAuthority::parse(text).unwrap()
}

#[test]
fn cached_resolution_carries_the_full_context_and_matches_a_fresh_one() {
    let mut state = RegistryState::new(RegistryId::server("srv-a").unwrap());
    add(&mut state, 0, definition("docs", "files", 1));
    let name = NamespaceId::new("docs").unwrap();

    let mut cache = ResolutionCache::new();
    assert!(cache.is_empty());
    let cached = cache
        .resolve(&state, authority("EXAMPLE.test"), &name)
        .unwrap();

    assert_eq!(cached.server_authority(), &authority("example.test"));
    assert_eq!(cached.registry_id(), state.registry_id());
    assert_eq!(cached.namespace_id(), &name);
    assert_eq!(cached.handler().as_str(), "files");
    assert_eq!(cached.schema_version(), 1);
    assert_eq!(cached.registry_generation(), 1);
    assert_eq!(
        cached,
        state
            .resolve_context(authority("example.test"), &name)
            .unwrap()
    );

    // A second resolve is a validated hit: same context, one entry.
    let again = cache
        .resolve(&state, authority("example.test"), &name)
        .unwrap();
    assert_eq!(again, cached);
    assert_eq!(cache.len(), 1);
    assert_eq!(cache.get(&authority("example.test"), &name), Some(&cached));
    cache.validate(&state, &cached).unwrap();
}

#[test]
fn stale_generation_context_cannot_be_reused() {
    let mut state = RegistryState::new(RegistryId::server("srv-a").unwrap());
    add(&mut state, 0, definition("docs", "files", 1));
    let name = NamespaceId::new("docs").unwrap();

    let mut cache = ResolutionCache::new();
    let stale = cache
        .resolve(&state, authority("example.test"), &name)
        .unwrap();
    assert_eq!(stale.registry_generation(), 1);

    // Any mutation steps the generation; the captured context is stale.
    state
        .update(&authorizer(), &context(), 1, definition("docs", "wiki", 2))
        .unwrap();
    assert_eq!(state.generation(), 2);

    assert_eq!(
        cache.validate(&state, &stale),
        Err(RegistryStateError::GenerationConflict {
            expected: 1,
            actual: 2,
        })
    );
    assert_eq!(cache.invalidate_stale(&state), 1);
    assert!(cache.is_empty());

    // Resolving again re-resolves from the state: the fresh context
    // names the new handler, schema version and generation, and the
    // stale snapshot is unchanged and still refused.
    let fresh = cache
        .resolve(&state, authority("example.test"), &name)
        .unwrap();
    assert_ne!(fresh, stale);
    assert_eq!(fresh.handler().as_str(), "wiki");
    assert_eq!(fresh.schema_version(), 2);
    assert_eq!(fresh.registry_generation(), 2);
    assert_eq!(stale.handler().as_str(), "files");
    assert!(cache.validate(&state, &stale).is_err());
    cache.validate(&state, &fresh).unwrap();
}

#[test]
fn revoked_namespace_is_never_served_from_the_cache() {
    let mut state = RegistryState::new(RegistryId::server("srv-a").unwrap());
    add(&mut state, 0, definition("docs", "files", 1));
    let name = NamespaceId::new("docs").unwrap();

    let mut cache = ResolutionCache::new();
    cache
        .resolve(&state, authority("example.test"), &name)
        .unwrap();

    state.revoke(&authorizer(), &context(), 1, &name).unwrap();
    assert!(
        cache
            .resolve(&state, authority("example.test"), &name)
            .is_err()
    );
}
