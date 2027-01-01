//! Cross-module property tests for `session_synth::manifest` and `app_level`.
//!
//! Run telemetry:
//! - Model: Gemini (generic runtime name)
//! - Run UTC: 2026-12-25T20:54:04Z (America/Chicago: 2026-12-25T14:54:04-06:00)
//! - Seed: Gemini|2026-12-25T20:54:04Z|2026-12-25T14:54:04-06:00
//! - Slice: `session_synth/manifest.rs` (#05) x `app_level.rs` (#06)
//!
//! ABI drift-audit scope (Run 234, 2026-12-31T23:31:45Z):
//! Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` at `da792fe06245`.
//! This file is a pure Rust `id-caps` session manifest and app-level property-based test suite with no FFI exports,
//! host shims, or Roc platform bindings; zero ABI drift found (Refs #20792, Refs #20785).

use std::collections::BTreeSet;

use id_caps::app_level::{
    AppLevel, DECLARED_LEVEL_UNCOVERED, DeclaredLevel, InputClass, check_declared, embed_levels,
    integrate_levels,
};
use id_caps::session_synth::{StorageAccessMode, StorageScopeKind, StorageScopePolicy};
use proptest::prelude::*;

const ALL_INPUT_CLASSES: [InputClass; 5] = [
    InputClass::Declared,
    InputClass::Journal,
    InputClass::GraphSnapshot,
    InputClass::ExternalCaptures,
    InputClass::PhaseRecords,
];

fn arb_scope_kind() -> impl Strategy<Value = StorageScopeKind> {
    prop::sample::select(vec![
        StorageScopeKind::PerWorldUser,
        StorageScopeKind::PerWorld,
        StorageScopeKind::PerUser,
    ])
}

fn arb_access_mode() -> impl Strategy<Value = StorageAccessMode> {
    prop::sample::select(vec![StorageAccessMode::Ro, StorageAccessMode::Rw])
}

fn arb_storage_policy() -> impl Strategy<Value = StorageScopePolicy> {
    (
        arb_scope_kind(),
        arb_access_mode(),
        prop::option::of(1u64..=10_000_000),
        prop::option::of(1u64..=10_000),
    )
        .prop_map(|(scope, mode, max_bytes, max_files)| {
            StorageScopePolicy::new(scope, mode, max_bytes, max_files)
        })
}

fn arb_input_classes() -> impl Strategy<Value = BTreeSet<InputClass>> {
    prop::collection::btree_set(prop::sample::select(ALL_INPUT_CLASSES.to_vec()), 0..=5)
}

fn arb_app_level() -> impl Strategy<Value = AppLevel> {
    (arb_input_classes(), any::<bool>(), any::<bool>()).prop_map(|(classes, outward, certified)| {
        AppLevel {
            classes,
            outward,
            certified,
        }
    })
}

proptest! {
    #[test]
    fn storage_scope_policy_wire_names_and_narrow_semilattice_laws(
        a in arb_storage_policy(),
        b in arb_storage_policy(),
        c in arb_storage_policy(),
    ) {
        prop_assert_eq!(StorageScopeKind::from_wire_name(a.scope.wire_name()), Some(a.scope));
        prop_assert_eq!(StorageAccessMode::from_wire_name(a.mode.wire_name()), Some(a.mode));

        prop_assert_eq!(a.narrow(&b), b.narrow(&a));
        prop_assert_eq!(a.narrow(&b).narrow(&c), a.narrow(&b.narrow(&c)));
        prop_assert_eq!(a.narrow(&a), a.clone());

        let met = a.narrow(&b);
        prop_assert!(met.scope <= a.scope && met.scope <= b.scope);
        prop_assert!(met.mode <= a.mode && met.mode <= b.mode);
        if let (Some(ma), Some(mb)) = (a.max_bytes, b.max_bytes) {
            prop_assert_eq!(met.max_bytes, Some(ma.min(mb)));
        }
        if let (Some(fa), Some(fb)) = (a.max_files, b.max_files) {
            prop_assert_eq!(met.max_files, Some(fa.min(fb)));
        }
    }

    #[test]
    fn storage_partition_digest_respects_scope_isolation_boundaries(
        mode in arb_access_mode(),
        world_a in "w-[a-z0-9]{2,8}",
        world_b in "w-[a-z0-9]{2,8}",
        pk_a in any::<[u8; 32]>(),
        pk_b in any::<[u8; 32]>(),
    ) {
        let per_world = StorageScopePolicy::new(StorageScopeKind::PerWorld, mode, None, None);
        prop_assert_eq!(
            per_world.partition_digest(&world_a, &pk_a),
            per_world.partition_digest(&world_a, &pk_b)
        );
        if world_a != world_b {
            prop_assert_ne!(
                per_world.partition_digest(&world_a, &pk_a),
                per_world.partition_digest(&world_b, &pk_a)
            );
        }

        let per_user = StorageScopePolicy::new(StorageScopeKind::PerUser, mode, None, None);
        prop_assert_eq!(
            per_user.partition_digest(&world_a, &pk_a),
            per_user.partition_digest(&world_b, &pk_a)
        );
        if pk_a != pk_b {
            prop_assert_ne!(
                per_user.partition_digest(&world_a, &pk_a),
                per_user.partition_digest(&world_a, &pk_b)
            );
        }

        let per_world_user =
            StorageScopePolicy::new(StorageScopeKind::PerWorldUser, mode, None, None);
        if world_a != world_b || pk_a != pk_b {
            prop_assert_ne!(
                per_world_user.partition_digest(&world_a, &pk_a),
                per_world_user.partition_digest(&world_b, &pk_b)
            );
        }
    }

    #[test]
    fn app_level_integration_embedding_and_declared_coverage_hold(
        a in arb_app_level(),
        b in arb_app_level(),
        c in arb_app_level(),
        declared_classes in arb_input_classes(),
        declared_outward in any::<bool>(),
    ) {
        prop_assert_eq!(integrate_levels(&a, &b), integrate_levels(&b, &a));
        prop_assert_eq!(
            integrate_levels(&integrate_levels(&a, &b), &c),
            integrate_levels(&a, &integrate_levels(&b, &c))
        );
        prop_assert_eq!(integrate_levels(&a, &a), a.clone());
        prop_assert_eq!(integrate_levels(&a, &AppLevel::pure()), a.clone());

        let embedded = embed_levels(a.clone(), vec![b.clone()]);
        let ranks = embedded.rank_vector();
        prop_assert_eq!(ranks.len(), 2);
        prop_assert_eq!(ranks[0], a.rank());
        prop_assert_eq!(ranks[1], b.rank());
        prop_assert_eq!(embedded.all_certified(), a.certified && b.certified);

        let declared = DeclaredLevel {
            classes: declared_classes,
            outward: declared_outward,
        };
        let check = check_declared(&declared, &a);
        let should_pass = a.certified
            && a.classes.is_subset(&declared.classes)
            && (!a.outward || declared.outward);
        prop_assert_eq!(check.is_ok(), should_pass);
        if let Err(refusal) = check {
            prop_assert_eq!(refusal.code, DECLARED_LEVEL_UNCOVERED);
            prop_assert_eq!(refusal.uncertified, !a.certified);
            prop_assert_eq!(refusal.missing_outward, a.outward && !declared.outward);
        }
    }

    #[test]
    fn policy_narrowing_and_level_integration_preserve_monotonicity(
        p1 in arb_storage_policy(),
        p2 in arb_storage_policy(),
        l1 in arb_app_level(),
        l2 in arb_app_level(),
    ) {
        let narrowed = p1.narrow(&p2);
        prop_assert!(narrowed.scope <= p1.scope);
        prop_assert!(narrowed.mode <= p1.mode);

        let integrated = integrate_levels(&l1, &l2);
        prop_assert!(l1.classes.is_subset(&integrated.classes));
        prop_assert!(l2.classes.is_subset(&integrated.classes));
        prop_assert_eq!(integrated.certified, l1.certified && l2.certified);
        if l1.outward || l2.outward {
            prop_assert!(integrated.outward);
        }
    }
}
