//! Property-based tests for `id_caps::session_synth::platforms`
//! (`IDEA-0452`, `IDEA-0539`, `IDEA-0579`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::platform_declaration::{RESERVED_EXTENSIONS, validate_platform_declaration};
use id_caps::session_synth::platforms::{
    BuiltinSurface, all_builtin_surface_declarations, default_surface_identity,
    platform_aliases_match, verify_all_builtin_surfaces_conformance,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

fn arb_surface() -> impl Strategy<Value = BuiltinSurface> {
    (0..BuiltinSurface::ALL.len()).prop_map(|i| BuiltinSurface::ALL[i])
}

fn arb_known_token() -> impl Strategy<Value = &'static str> {
    prop::sample::select(vec![
        "web_html",
        "roc-html",
        "web_wasm",
        "roc-web-wasm",
        "cli_terminal",
        "roc-stdio",
        "roc-ssh",
        "roc-telnet",
        "gemini",
        "roc-gemini",
        "gopher",
        "roc-gopher",
        "world_session",
        "roc-world",
    ])
}

proptest! {
    #[test]
    fn builtin_surface_parse_and_serde_bijection(
        surface in arb_surface(),
        unknown in "[a-z]{1,4}_unknown_[0-9]{1,4}",
    ) {
        prop_assert_eq!(BuiltinSurface::parse(surface.canonical_name()), Some(surface));
        prop_assert_eq!(BuiltinSurface::parse(surface.app_manifest_alias()), Some(surface));
        prop_assert!(platform_aliases_match(surface.canonical_name(), surface.app_manifest_alias()));
        prop_assert!(platform_aliases_match(surface.app_manifest_alias(), surface.canonical_name()));

        let json = serde_json::to_string(&surface).unwrap();
        let decoded: BuiltinSurface = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, surface);

        prop_assert_eq!(BuiltinSurface::parse(&unknown), None);
        prop_assert!(!platform_aliases_match(&unknown, surface.canonical_name()));
        prop_assert!(!platform_aliases_match(surface.canonical_name(), &unknown));
    }

    #[test]
    fn platform_aliases_match_is_reflexive_symmetric_and_separates_transports(
        a in arb_known_token(),
        b in arb_known_token(),
    ) {
        prop_assert!(platform_aliases_match(a, a));
        prop_assert_eq!(platform_aliases_match(a, b), platform_aliases_match(b, a));

        // Distinct CLI transport aliases must never conflate with each other.
        let cli_transports = ["roc-stdio", "roc-ssh", "roc-telnet"];
        if cli_transports.contains(&a) && cli_transports.contains(&b) && a != b {
            prop_assert!(!platform_aliases_match(a, b));
        }

        // Two tokens belonging to different BuiltinSurfaces must never match.
        if BuiltinSurface::parse(a) != BuiltinSurface::parse(b) {
            prop_assert!(!platform_aliases_match(a, b));
        }
    }

    #[test]
    fn default_identities_are_deterministic_and_pairwise_distinct(
        a in arb_surface(),
        b in arb_surface(),
    ) {
        let id_a1 = default_surface_identity(a);
        let id_a2 = default_surface_identity(a);
        prop_assert_eq!(id_a1, id_a2);

        let id_b = default_surface_identity(b);
        prop_assert_eq!(id_a1 == id_b, a == b);
    }

    #[test]
    fn builtin_declarations_validate_and_pass_conformance_across_epochs(
        epoch in any::<u64>(),
        issued_at in any::<u64>(),
    ) {
        let identity = default_surface_identity(BuiltinSurface::WorldSession);
        let decls = all_builtin_surface_declarations(identity, epoch, issued_at);
        prop_assert_eq!(decls.len(), BuiltinSurface::ALL.len());

        let expected_reserved: BTreeSet<&str> = RESERVED_EXTENSIONS.iter().copied().collect();
        for (surface, decl) in BuiltinSurface::ALL.iter().copied().zip(decls.iter()) {
            prop_assert_eq!(decl.epoch, epoch);
            prop_assert_eq!(decl.issued_at, issued_at);
            prop_assert!(validate_platform_declaration(decl, &PROVIDER_REGISTRY).is_ok());

            let got_reserved: BTreeSet<&str> = decl
                .reserved_extensions
                .iter()
                .map(String::as_str)
                .collect();
            prop_assert_eq!(&got_reserved, &expected_reserved);

            // Gemini and Gopher surfaces are strictly L1Pure.
            if matches!(surface, BuiltinSurface::Gemini | BuiltinSurface::Gopher) {
                for cap in &decl.offered_capabilities {
                    prop_assert_eq!(
                        PROVIDER_REGISTRY.min_purity_level_for_name(cap),
                        PurityLevel::L1Pure,
                        "surface {:?} offered non-L1Pure cap {}",
                        surface,
                        cap
                    );
                }
                prop_assert!(!decl.offered_capabilities.iter().any(|c| c == "embed.slot" || c == "http.fetch"));
            }
        }

        let reports = verify_all_builtin_surfaces_conformance(
            identity,
            epoch,
            issued_at,
            &PROVIDER_REGISTRY,
        );
        prop_assert_eq!(reports.len(), BuiltinSurface::ALL.len());
        for report in &reports {
            prop_assert_eq!(report.failed, 0);
            prop_assert!(report.all_passed());
        }
    }
}
