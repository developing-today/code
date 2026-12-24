//! Property-based tests for `session_synth` submodules (`platforms.rs`, `mod.rs`, `manifest.rs`).
//!
//! Run telemetry: `Gemini` | `2026-12-23T17:06:16Z` (`2026-12-23T11:06:16-06:00`).

use std::collections::BTreeSet;

use id_caps::session_synth::manifest::{
    StorageAccessMode, StorageScopeKind, StorageScopePolicy,
};
use id_caps::session_synth::platforms::{
    BuiltinSurface, all_builtin_surface_declarations, default_surface_identity,
    platform_aliases_match, verify_all_builtin_surfaces_conformance,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn arb_surface() -> impl Strategy<Value = BuiltinSurface> {
    prop_oneof![
        Just(BuiltinSurface::WebHtml),
        Just(BuiltinSurface::WebWasm),
        Just(BuiltinSurface::CliTerminal),
        Just(BuiltinSurface::Gemini),
        Just(BuiltinSurface::Gopher),
        Just(BuiltinSurface::WorldSession),
    ]
}

fn arb_scope_kind() -> impl Strategy<Value = StorageScopeKind> {
    prop_oneof![
        Just(StorageScopeKind::PerWorldUser),
        Just(StorageScopeKind::PerWorld),
        Just(StorageScopeKind::PerUser),
    ]
}

fn arb_access_mode() -> impl Strategy<Value = StorageAccessMode> {
    prop_oneof![Just(StorageAccessMode::Ro), Just(StorageAccessMode::Rw)]
}

fn arb_storage_policy() -> impl Strategy<Value = StorageScopePolicy> {
    (
        arb_scope_kind(),
        arb_access_mode(),
        proptest::option::of(1u64..=10_000_000u64),
        proptest::option::of(1u64..=100_000u64),
    )
        .prop_map(|(scope, mode, max_bytes, max_files)| {
            StorageScopePolicy::new(scope, mode, max_bytes, max_files)
        })
}

fn arb_custom_platform_name() -> impl Strategy<Value = String> {
    "[a-z]{2,8}-[0-9]{1,4}".prop_map(|s| format!("custom-{s}"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn builtin_surface_parse_alias_and_identity_invariants(surface in arb_surface()) {
        let canon = surface.canonical_name();
        let alias = surface.app_manifest_alias();

        prop_assert_eq!(BuiltinSurface::parse(canon), Some(surface));
        prop_assert_eq!(BuiltinSurface::parse(alias), Some(surface));

        // Alias matching is reflexive and symmetric between canonical name and primary alias.
        prop_assert!(platform_aliases_match(canon, canon));
        prop_assert!(platform_aliases_match(alias, alias));
        prop_assert!(platform_aliases_match(canon, alias));
        prop_assert!(platform_aliases_match(alias, canon));

        // Deterministic operator identity per built-in surface.
        prop_assert_eq!(
            default_surface_identity(surface),
            default_surface_identity(surface)
        );

        let Ok(encoded) = serde_json::to_string(&surface) else {
            prop_assert!(false, "BuiltinSurface serialization failed");
            return Ok(());
        };
        let Ok(decoded) = serde_json::from_str::<BuiltinSurface>(&encoded) else {
            prop_assert!(false, "BuiltinSurface deserialization failed");
            return Ok(());
        };
        prop_assert_eq!(decoded, surface);
    }

    #[test]
    fn custom_platform_names_match_only_identically(
        a in arb_custom_platform_name(),
        b in arb_custom_platform_name(),
    ) {
        prop_assert_eq!(BuiltinSurface::parse(&a), None);
        prop_assert!(platform_aliases_match(&a, &a));
        prop_assert_eq!(platform_aliases_match(&a, &b), a == b);
    }

    #[test]
    fn all_builtin_surfaces_declarations_and_conformance_count(
        surface in arb_surface(),
        epoch in 1u64..=10_000u64,
        issued_at in 1u64..=1_000_000u64,
    ) {
        let identity = default_surface_identity(surface);
        let decls = all_builtin_surface_declarations(identity, epoch, issued_at);
        prop_assert_eq!(decls.len(), BuiltinSurface::ALL.len());

        let reports =
            verify_all_builtin_surfaces_conformance(identity, epoch, issued_at, &PROVIDER_REGISTRY);
        prop_assert_eq!(reports.len(), BuiltinSurface::ALL.len());
    }

    #[test]
    fn storage_scope_policy_narrow_is_meet_semilattice(
        p1 in arb_storage_policy(),
        p2 in arb_storage_policy(),
        p3 in arb_storage_policy(),
    ) {
        // Meet semilattice laws: commutativity, associativity, idempotence.
        prop_assert_eq!(p1.narrow(&p2), p2.narrow(&p1));
        prop_assert_eq!(p1.narrow(&p2).narrow(&p3), p1.narrow(&p2.narrow(&p3)));
        prop_assert_eq!(p1.narrow(&p1), p1.clone());

        let narrowed = p1.narrow(&p2);
        prop_assert!(narrowed.scope <= p1.scope && narrowed.scope <= p2.scope);
        prop_assert!(narrowed.mode <= p1.mode && narrowed.mode <= p2.mode);
        let default_disclosure = narrowed.default_disclosure();
        prop_assert_eq!(narrowed.disclosure.as_str(), default_disclosure.as_str());

        // Wire-name round-trips for scope and access mode.
        prop_assert_eq!(
            StorageScopeKind::from_wire_name(narrowed.scope.wire_name()),
            Some(narrowed.scope)
        );
        prop_assert_eq!(
            StorageAccessMode::from_wire_name(narrowed.mode.wire_name()),
            Some(narrowed.mode)
        );
    }

    #[test]
    fn storage_scope_partition_digest_respects_isolation_boundaries(
        world_a in "[a-z0-9_-]{1,16}",
        world_b in "[a-z0-9_-]{1,16}",
        pk_a in any::<[u8; 32]>(),
        pk_b in any::<[u8; 32]>(),
        mode in arb_access_mode(),
    ) {
        let per_world_user = StorageScopePolicy::new(StorageScopeKind::PerWorldUser, mode, None, None);
        let per_world = StorageScopePolicy::new(StorageScopeKind::PerWorld, mode, None, None);
        let per_user = StorageScopePolicy::new(StorageScopeKind::PerUser, mode, None, None);

        // Determinism.
        prop_assert_eq!(
            per_world_user.partition_digest(&world_a, &pk_a),
            per_world_user.partition_digest(&world_a, &pk_a)
        );

        // PerWorld is invariant to user_pk; PerUser is invariant to world_id.
        prop_assert_eq!(
            per_world.partition_digest(&world_a, &pk_a),
            per_world.partition_digest(&world_a, &pk_b)
        );
        prop_assert_eq!(
            per_user.partition_digest(&world_a, &pk_a),
            per_user.partition_digest(&world_b, &pk_a)
        );

        // Distinct scope kinds never collide for the same (world_id, user_pk).
        let d_pwu = per_world_user.partition_digest(&world_a, &pk_a);
        let d_pw = per_world.partition_digest(&world_a, &pk_a);
        let d_pu = per_user.partition_digest(&world_a, &pk_a);
        prop_assert_ne!(d_pwu, d_pw);
        prop_assert_ne!(d_pwu, d_pu);
        prop_assert_ne!(d_pw, d_pu);
    }
}

#[test]
fn default_surface_identities_are_pairwise_distinct() {
    let mut seen = BTreeSet::new();
    for surface in BuiltinSurface::ALL {
        let id = default_surface_identity(surface);
        assert!(seen.insert(id.0), "duplicate surface identity");
    }
    assert_eq!(seen.len(), BuiltinSurface::ALL.len());
}
