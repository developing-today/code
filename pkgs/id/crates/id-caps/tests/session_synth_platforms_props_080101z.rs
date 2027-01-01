//! Property-based tests for `id_caps::session_synth::platforms` (Run 080101z).
//!
//! Covers `BuiltinSurface` parsing, alias matching symmetry and non-conflation,
//! deterministic distinct `default_surface_identity` derivation, metadata and
//! conformance-kit invariants across all 6 built-in declarations, and strict
//! `L1Pure` capability ceilings on Gemini and Gopher surfaces.

use id_caps::conformance_kit::run_core_conformance_kit;
use id_caps::platform_declaration::{RESERVED_EXTENSIONS, validate_platform_declaration};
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

fn arb_platform_token() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::from("web_html")),
        Just(String::from("roc-html")),
        Just(String::from("web_wasm")),
        Just(String::from("roc-web-wasm")),
        Just(String::from("cli_terminal")),
        Just(String::from("roc-stdio")),
        Just(String::from("roc-ssh")),
        Just(String::from("roc-telnet")),
        Just(String::from("gemini")),
        Just(String::from("roc-gemini")),
        Just(String::from("gopher")),
        Just(String::from("roc-gopher")),
        Just(String::from("world_session")),
        Just(String::from("roc-world")),
        "[a-z]{2,8}-[a-z]{2,8}",
    ]
}

proptest! {
    #[test]
    fn builtin_surface_parse_alias_symmetry_and_serde_roundtrip(
        surface in arb_surface(),
        left in arb_platform_token(),
        right in arb_platform_token(),
    ) {
        let canonical = surface.canonical_name();
        let alias = surface.app_manifest_alias();

        prop_assert_eq!(BuiltinSurface::parse(canonical), Some(surface));
        prop_assert_eq!(BuiltinSurface::parse(alias), Some(surface));
        prop_assert!(platform_aliases_match(canonical, alias));
        prop_assert!(platform_aliases_match(alias, canonical));

        // Reflexivity and symmetry of platform_aliases_match.
        prop_assert!(platform_aliases_match(&left, &left));
        prop_assert_eq!(
            platform_aliases_match(&left, &right),
            platform_aliases_match(&right, &left)
        );

        let encoded = serde_json::to_string(&surface);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<BuiltinSurface, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(surface));
        }
    }

    #[test]
    fn cli_transport_aliases_match_canonical_without_conflating_each_other(
        idx_a in 0usize..3,
        idx_b in 0usize..3,
    ) {
        let aliases = ["roc-stdio", "roc-ssh", "roc-telnet"];
        if let (Some(&a), Some(&b)) = (aliases.get(idx_a), aliases.get(idx_b)) {
            prop_assert_eq!(BuiltinSurface::parse(a), Some(BuiltinSurface::CliTerminal));
            prop_assert!(platform_aliases_match("cli_terminal", a));
            prop_assert!(platform_aliases_match(a, "cli_terminal"));
            prop_assert_eq!(platform_aliases_match(a, b), idx_a == idx_b);
        }
    }

    #[test]
    fn default_surface_identities_are_deterministic_and_distinct(
        a in arb_surface(),
        b in arb_surface(),
    ) {
        let id_a1 = default_surface_identity(a);
        let id_a2 = default_surface_identity(a);
        let id_b = default_surface_identity(b);

        prop_assert_eq!(id_a1, id_a2);
        prop_assert_eq!(id_a1 == id_b, a == b);
    }

    #[test]
    fn builtin_declarations_honor_metadata_and_pass_validation_and_conformance(
        surface in arb_surface(),
        epoch in 1u64..=10_000,
        issued_at in 0u64..=2_000_000_000,
    ) {
        let identity = default_surface_identity(surface);
        let decl = surface.declaration(identity, epoch, issued_at);

        prop_assert_eq!(decl.identity, identity);
        prop_assert_eq!(decl.epoch, epoch);
        prop_assert_eq!(decl.issued_at, issued_at);
        prop_assert_eq!(decl.expires_at, None);
        for ext in RESERVED_EXTENSIONS {
            prop_assert!(decl.reserved_extensions.iter().any(|e| e == ext));
        }

        prop_assert!(validate_platform_declaration(&decl, None).is_ok());

        let report = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);
        prop_assert_eq!(report.failed, 0);
        prop_assert_eq!(report.passed, report.total);
    }

    #[test]
    fn all_builtin_surfaces_batch_helpers_and_l1_pure_ceilings(
        epoch in 1u64..=1000,
        issued_at in 0u64..=1_000_000,
    ) {
        let identity = default_surface_identity(BuiltinSurface::WebHtml);
        let decls = all_builtin_surface_declarations(identity, epoch, issued_at);
        prop_assert_eq!(decls.len(), BuiltinSurface::ALL.len());

        let reports =
            verify_all_builtin_surfaces_conformance(identity, epoch, issued_at, &PROVIDER_REGISTRY);
        prop_assert_eq!(reports.len(), BuiltinSurface::ALL.len());
        for report in &reports {
            prop_assert_eq!(report.failed, 0);
        }

        for pure_surface in [BuiltinSurface::Gemini, BuiltinSurface::Gopher] {
            let decl = pure_surface.declaration(
                default_surface_identity(pure_surface),
                epoch,
                issued_at,
            );
            for forbidden in ["embed.slot", "http.fetch", "fs.sandbox.read", "fs.sandbox.write"] {
                prop_assert!(!decl.offered_capabilities.iter().any(|c| c == forbidden));
            }
            prop_assert!(
                !decl
                    .offered_capabilities
                    .iter()
                    .any(|c| c.starts_with("layout.inspect."))
            );
        }
    }
}
