//! Cross-module property tests for `session_synth::platforms` and `world_caps::purity`.
//!
//! Telemetry: model=Gemini (generic), run_utc=2026-12-25T09:54:14Z,
//! run_chicago=2026-12-25T03:54:14-06:00,
//! seed=Gemini|2026-12-25T09:54:14Z|2026-12-25T03:54:14-06:00.

use id_caps::session_synth::platforms::{
    BuiltinSurface, all_builtin_surface_declarations, default_surface_identity,
    platform_aliases_match, verify_all_builtin_surfaces_conformance,
};
use id_caps::world_caps::{PurityLevel, min_purity_level_for_known_provider};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

const ALL_PURITY_LEVELS: [PurityLevel; 7] = [
    PurityLevel::L1Pure,
    PurityLevel::L2ReproducibleWithDeps,
    PurityLevel::L3JournalPure,
    PurityLevel::L4GraphContained,
    PurityLevel::L5FetchImpure,
    PurityLevel::L6GathererPipeline,
    PurityLevel::UnscopedImpure,
];

fn arb_surface() -> impl Strategy<Value = BuiltinSurface> {
    (0usize..BuiltinSurface::ALL.len()).prop_map(|i| BuiltinSurface::ALL[i])
}

fn arb_purity_level() -> impl Strategy<Value = PurityLevel> {
    (0usize..ALL_PURITY_LEVELS.len()).prop_map(|i| ALL_PURITY_LEVELS[i])
}

proptest! {
    #[test]
    fn builtin_surfaces_parse_alias_and_conformance_invariants(
        surface in arb_surface(),
        epoch in 1u64..10_000,
        now_secs in 1_700_000_000u64..2_000_000_000,
    ) {
        // Canonical name and app manifest alias both parse back to the surface.
        let canon = surface.canonical_name();
        let alias = surface.app_manifest_alias();
        prop_assert_eq!(BuiltinSurface::parse(canon), Some(surface));
        prop_assert_eq!(BuiltinSurface::parse(alias), Some(surface));
        prop_assert!(platform_aliases_match(canon, alias));
        prop_assert!(platform_aliases_match(alias, canon));
        prop_assert!(BuiltinSurface::parse("nonexistent-surface-095414z").is_none());

        // Builtin declaration matches default identity and passes conformance suite.
        let ident = default_surface_identity(surface);
        let decl = surface.declaration(ident, epoch, now_secs);
        prop_assert!(!decl.digest().is_empty());

        let all_decls = all_builtin_surface_declarations(ident, epoch, now_secs);
        prop_assert_eq!(all_decls.len(), BuiltinSurface::ALL.len());
        let reports = verify_all_builtin_surfaces_conformance(ident, epoch, now_secs, &PROVIDER_REGISTRY);
        prop_assert!(reports.iter().all(|r| r.all_passed()));
    }

    #[test]
    fn purity_level_semilattice_and_provider_registry_invariants(
        a in arb_purity_level(),
        b in arb_purity_level(),
        c in arb_purity_level(),
        entry_idx in 0usize..PROVIDER_REGISTRY.entries().len(),
    ) {
        // Wire name round-trip and certified boundary.
        prop_assert_eq!(PurityLevel::from_wire_name(a.wire_name()), Some(a));
        prop_assert_eq!(a.is_certified(), a != PurityLevel::UnscopedImpure);
        prop_assert!(a.ordinal() >= 1 && a.ordinal() <= 7);

        // Join semilattice laws: commutative, associative, idempotent, identity, absorbing top.
        prop_assert_eq!(a.join(b), b.join(a));
        prop_assert_eq!(a.join(b).join(c), a.join(b.join(c)));
        prop_assert_eq!(a.join(a), a);
        prop_assert_eq!(a.join(PurityLevel::L1Pure), a);
        prop_assert_eq!(a.join(PurityLevel::UnscopedImpure), PurityLevel::UnscopedImpure);
        prop_assert_eq!(a.to_legacy_class().is_pure(), a == PurityLevel::L1Pure);

        // ProviderRegistry agrees with min_purity_level_for_known_provider and fails closed on unknown.
        let entry = &PROVIDER_REGISTRY.entries()[entry_idx];
        prop_assert_eq!(
            PROVIDER_REGISTRY.min_purity_level_for_name(entry.name),
            min_purity_level_for_known_provider(entry.name)
        );
        prop_assert_eq!(
            PROVIDER_REGISTRY.min_purity_level_for_name("unknown.provider.095414z"),
            PurityLevel::UnscopedImpure
        );
    }
}
