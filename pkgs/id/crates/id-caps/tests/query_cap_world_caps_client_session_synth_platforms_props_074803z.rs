#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `query_cap`, `world_caps::client`, and `session_synth::platforms`
//! (`id-caps` audit batch `20261223-074803z`, Refs #4403, Refs #25105).

use id_caps::query_cap::ServeError;
use id_caps::session_synth::platforms::{
    BuiltinSurface, all_builtin_surface_declarations, default_surface_identity,
    platform_aliases_match, verify_all_builtin_surfaces_conformance,
};
use id_caps::world_caps::{
    CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_MANIFEST, CLIENT_FILE_READ_NAME,
    CLIENT_NOTIFY_MANIFEST, CLIENT_NOTIFY_NAME, MAX_CLIENT_FILE_READ_BYTES,
    MAX_CLIENT_NOTIFY_RESPONSE_BYTES, PROVIDER_REGISTRY,
};
use proptest::prelude::*;
use std::collections::BTreeSet;

fn arb_surface() -> impl Strategy<Value = BuiltinSurface> {
    (0..BuiltinSurface::ALL.len()).prop_map(|idx| BuiltinSurface::ALL[idx])
}

fn arb_serve_error() -> impl Strategy<Value = ServeError> {
    prop_oneof![
        Just(ServeError::Expired),
        Just(ServeError::DigestMismatch),
        Just(ServeError::DigestNotInSet),
        Just(ServeError::FrontierMismatch),
    ]
}

proptest! {
    #[test]
    fn query_cap_serve_error_classes_are_stable_and_non_empty(err in arb_serve_error()) {
        let class = err.class();
        prop_assert!(class.starts_with("cap_"));
        prop_assert!(!err.to_string().is_empty());
    }

    #[test]
    fn world_caps_client_manifests_and_limits_consistent(
        idx in 0..CLIENT_CATALOG_ENTRIES.len(),
    ) {
        prop_assert_eq!(CLIENT_CATALOG_ENTRIES.len(), 2);
        prop_assert_eq!(CLIENT_FILE_READ_MANIFEST.name, CLIENT_FILE_READ_NAME);
        prop_assert_eq!(CLIENT_NOTIFY_MANIFEST.name, CLIENT_NOTIFY_NAME);
        prop_assert_eq!(MAX_CLIENT_FILE_READ_BYTES, 32_768);
        prop_assert_eq!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES, 1024);
        prop_assert!(!CLIENT_CATALOG_ENTRIES[idx].name.is_empty());
    }

    #[test]
    fn builtin_surface_parse_alias_match_and_conformance(
        surface in arb_surface(),
        other in arb_surface(),
        epoch in 1u64..10_000u64,
        issued_at in 1u64..1_000_000u64,
    ) {
        let canon = surface.canonical_name();
        let alias = surface.app_manifest_alias();
        prop_assert_eq!(BuiltinSurface::parse(canon), Some(surface));
        prop_assert_eq!(BuiltinSurface::parse(alias), Some(surface));
        prop_assert!(platform_aliases_match(canon, alias));
        prop_assert!(platform_aliases_match(alias, canon));
        prop_assert_eq!(
            platform_aliases_match(canon, other.canonical_name()),
            surface == other
        );

        let id = default_surface_identity(surface);
        let decls = all_builtin_surface_declarations(id, epoch, issued_at);
        prop_assert_eq!(decls.len(), BuiltinSurface::ALL.len());
        let reports = verify_all_builtin_surfaces_conformance(
            id,
            epoch,
            issued_at,
            &PROVIDER_REGISTRY,
        );
        prop_assert_eq!(reports.len(), BuiltinSurface::ALL.len());

        let names: BTreeSet<&str> = BuiltinSurface::ALL
            .iter()
            .map(|s| s.canonical_name())
            .collect();
        prop_assert_eq!(names.len(), BuiltinSurface::ALL.len());
    }
}
