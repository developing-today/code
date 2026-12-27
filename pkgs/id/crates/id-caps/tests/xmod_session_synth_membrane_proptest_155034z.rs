//! Cross-module property tests for `session_synth::platforms` x `membrane`.
//!
//! Run telemetry: model=Gemini, utc=2026-12-25T15:50:34Z,
//! chicago=2026-12-25T09:50:34-06:00,
//! seed=Gemini|2026-12-25T15:50:34Z|2026-12-25T09:50:34-06:00.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::composition_purity::CompositionMode;
use id_caps::membrane::{Boundary, HandleId, Membrane, MembraneError};
use id_caps::session_synth::platforms::{
    BuiltinSurface, all_builtin_surface_declarations, default_surface_identity,
    platform_aliases_match, verify_all_builtin_surfaces_conformance,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, ProviderRegistry};
use proptest::prelude::*;

fn arb_surface() -> impl Strategy<Value = BuiltinSurface> {
    prop::sample::select(BuiltinSurface::ALL.to_vec())
}

fn arb_boundary() -> impl Strategy<Value = Boundary> {
    prop_oneof![
        Just(Boundary::Embed),
        Just(Boundary::Integrate),
        Just(Boundary::ExternalBridge),
    ]
}

proptest! {
    #[test]
    fn prop_builtin_surface_aliases_and_identities_are_consistent(
        s1 in arb_surface(),
        s2 in arb_surface(),
    ) {
        prop_assert_eq!(BuiltinSurface::parse(s1.canonical_name()), Some(s1));
        prop_assert_eq!(BuiltinSurface::parse(s1.app_manifest_alias()), Some(s1));

        prop_assert!(platform_aliases_match(s1.canonical_name(), s1.canonical_name()));
        prop_assert!(platform_aliases_match(s1.canonical_name(), s1.app_manifest_alias()));
        prop_assert!(platform_aliases_match(s1.app_manifest_alias(), s1.canonical_name()));

        let cross = platform_aliases_match(s1.canonical_name(), s2.app_manifest_alias());
        prop_assert_eq!(cross, s1 == s2);

        let id1 = default_surface_identity(s1);
        let id2 = default_surface_identity(s2);
        prop_assert_eq!(id1 == id2, s1 == s2);
    }

    #[test]
    fn prop_surface_capabilities_drive_membrane_derivation_and_accounting(
        surface in arb_surface(),
        epoch in 1u64..1000,
        issued_at in 1u64..1_000_000,
        boundaries in prop::collection::vec(arb_boundary(), 1..8),
    ) {
        let identity = default_surface_identity(surface);
        let decl = surface.declaration(identity, epoch, issued_at);
        prop_assert!(!decl.offered_capabilities.is_empty());

        let mut membrane = Membrane::new();
        prop_assert!(membrane.is_empty());

        let mut roots = Vec::new();
        for cap in &decl.offered_capabilities {
            let root = membrane.grant(cap);
            prop_assert!(membrane.is_root(root));
            prop_assert_eq!(membrane.depth(root), Some(0));
            prop_assert_eq!(membrane.parent(root), None);
            prop_assert_eq!(membrane.boundary(root), None);
            prop_assert_eq!(membrane.capability(root), Some(cap.as_str()));
            roots.push(root);
        }

        let mut current = roots[0];
        let first_cap = decl.offered_capabilities[0].as_str();
        for (idx, boundary) in boundaries.iter().copied().enumerate() {
            let child = membrane.derive(current, boundary, first_cap);
            prop_assert!(child.is_ok());
            if let Ok(child_id) = child {
                prop_assert!(!membrane.is_root(child_id));
                prop_assert_eq!(membrane.parent(child_id), Some(current));
                prop_assert_eq!(membrane.boundary(child_id), Some(boundary));
                prop_assert_eq!(membrane.depth(child_id), Some(idx + 1));
                prop_assert!(membrane.children(current).contains(&child_id));
                prop_assert_eq!(boundary.is_in_process(), !boundary.is_external());
                current = child_id;
            }
        }

        prop_assert_eq!(membrane.live_count() + membrane.revoked_count(), membrane.len());
        prop_assert_eq!(membrane.live_handles().len(), membrane.live_count());

        let unknown = HandleId(membrane.len() as u64 + 10);
        prop_assert_eq!(membrane.check(unknown), Err(MembraneError::UnknownHandle(unknown)));
        prop_assert_eq!(membrane.capability(unknown), None);
        prop_assert_eq!(membrane.depth(unknown), None);
    }

    #[test]
    fn prop_atomic_subtree_revocation_isolates_siblings(
        surface in arb_surface(),
        epoch in 1u64..100,
        issued_at in 1u64..10_000,
        chain_len in 2usize..7,
        cut_offset in 0usize..6,
    ) {
        let identity = default_surface_identity(surface);
        let decl = surface.declaration(identity, epoch, issued_at);
        let cap_a = decl.offered_capabilities[0].as_str();
        let cap_b = decl
            .offered_capabilities
            .get(1)
            .map_or(cap_a, String::as_str);

        let mut membrane = Membrane::new();
        let root_a = membrane.grant(cap_a);
        let root_b = membrane.grant(cap_b);

        let mut chain = vec![root_a];
        let mut cursor = root_a;
        for step in 0..chain_len {
            let boundary = match step % 3 {
                0 => Boundary::from(CompositionMode::Embed),
                1 => Boundary::from(CompositionMode::Integrate),
                _ => Boundary::ExternalBridge,
            };
            let next = membrane.derive(cursor, boundary, cap_a).unwrap();
            chain.push(next);
            cursor = next;
        }

        let cut_idx = cut_offset % chain.len();
        let cut_handle = chain[cut_idx];
        let expected_revoked: BTreeSet<HandleId> = chain[cut_idx..].iter().copied().collect();

        let invalidated = membrane.revoke(cut_handle).unwrap();
        prop_assert_eq!(invalidated, expected_revoked);

        // Idempotent second revocation returns empty set.
        let second = membrane.revoke(cut_handle).unwrap();
        prop_assert!(second.is_empty());

        // Ancestors above cut and sibling root remain live; revoked subtree cannot regrow.
        for &alive in &chain[..cut_idx] {
            prop_assert!(membrane.is_live(alive));
        }
        prop_assert!(membrane.is_live(root_b));

        for &dead in &chain[cut_idx..] {
            prop_assert!(!membrane.is_live(dead));
            prop_assert_eq!(membrane.capability(dead), Some(cap_a));
            let regrow = membrane.derive(dead, Boundary::Embed, cap_a);
            prop_assert!(matches!(regrow, Err(MembraneError::Revoked(_))));
        }

        prop_assert_eq!(membrane.live_count() + membrane.revoked_count(), membrane.len());
    }

    #[test]
    fn prop_all_builtin_surfaces_pass_core_conformance_across_epochs(
        epoch in 1u64..10_000,
        issued_at in 1u64..1_000_000,
    ) {
        let identity = default_surface_identity(BuiltinSurface::WebHtml);
        let decls = all_builtin_surface_declarations(identity, epoch, issued_at);
        prop_assert_eq!(decls.len(), BuiltinSurface::ALL.len());

        let registry = PROVIDER_REGISTRY;
        let reports = verify_all_builtin_surfaces_conformance(identity, epoch, issued_at, &registry);
        prop_assert_eq!(reports.len(), BuiltinSurface::ALL.len());
        for report in reports {
            prop_assert_eq!(report.failed, 0);
        }
    }
}
