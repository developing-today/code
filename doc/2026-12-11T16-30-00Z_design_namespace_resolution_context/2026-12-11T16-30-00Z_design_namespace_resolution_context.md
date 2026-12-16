# Namespace resolution context snapshot (#22060 / IDEA-0009)

## Request and intent

Add an immutable contextual key for a successful local namespace resolution. A context identifies the normalized server authority, local registry, namespace, handler and schema version, and the registry generation. Equality across the full tuple lets a caller distinguish stale resolution from a current one without treating handler dispatch or write-policy enforcement as implemented. This slice does not add a cache or adapter enforcement.

## Design

Add `NamespaceResolutionContext` in `id-store::namespace_registry` and a `RegistryState::resolve_context` method adjacent to `resolve`. The method accepts the already-normalized `ServerAuthority` because a registry state's durable identity is a `RegistryId`, not necessarily a URL authority. It resolves only currently defined namespaces and copies the full tuple into an owned value. Later registry mutations cannot change a captured snapshot. Existing lease semantics remain explicit through `resolve_live`; the new method does not invent a clock or change lease behavior.

The snapshot is not itself authorization, freshness enforcement, cache integration, or a write-policy decision. Consumers must compare it against a newly produced context when they need to validate freshness.

## Verified when

A focused lifecycle integration test proves (1) each tuple dimension affects equality, (2) a captured generation remains unchanged after mutation, and (3) missing, revoked, and expired namespaces do not produce a successful context. The exact remote test is `cargo test --manifest-path pkgs/id/Cargo.toml -p id-store --test namespace_resolution_context`.

---

## 2026-12-11T16-40-00Z Update: implementation boundary

The focused snapshot API and lifecycle test are implemented. IDEA-0009 remains `recorded`, not landed: existing `resolve_context` captures the tuple, but no cache integration or adapter-level write-policy enforcement is claimed. The additive API test did not have a valid regression red state against the old API; a compile-fail for the absent new API was intentionally not used as red evidence.

## References

- Issue #22060, IDEA-0009
- `pkgs/id/crates/id-store/src/namespace_registry.rs`
- `pkgs/id/crates/id-core/src/id_namespace.rs` (`ServerAuthority`)
