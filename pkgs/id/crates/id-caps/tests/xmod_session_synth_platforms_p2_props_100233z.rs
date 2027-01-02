//! Pass-2 property-based tests for `id_caps::session_synth::platforms`.
//!
//! Covers:
//! 1. `BuiltinSurface` canonical/alias parsing, `serde_json` round-trip, and rejection of unknown names.
//! 2. `platform_aliases_match` reflexivity, symmetry, canonical/alias bridging, and non-conflation
//!    of distinct CLI transport aliases (`roc-stdio`, `roc-ssh`, `roc-telnet`) and distinct surfaces.
//! 3. `default_surface_identity` determinism and pairwise distinctness across all 6 built-in surfaces.
//! 4. `validate_platform_declaration` and `run_core_conformance_kit` (`failed == 0`) for every
//!    built-in surface across arbitrary `(epoch, issued_at)`.
//! 5. `all_builtin_surface_declarations` and `verify_all_builtin_surfaces_conformance` ordering and counts.
//! 6. Strict purity capability exclusions on `Gemini`, `Gopher`, and `WebHtml` surfaces.
//! 7. `BuiltinSurface::declaration` dispatch equivalence with standalone platform constructors.
//!
//! Refs #10049, #10050, #6302.

use std::collections::BTreeSet;

use id_caps::conformance_kit::run_core_conformance_kit;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{RESERVED_EXTENSIONS, validate_platform_declaration};
use id_caps::session_synth::platforms::{
    BuiltinSurface, all_builtin_surface_declarations, android_platform_declaration,
    bevy_platform_declaration, cli_terminal_platform_declaration, default_surface_identity,
    gemini_surface_platform_declaration, godot_platform_declaration, gopher_platform_declaration,
    hw_shell_platform_declaration, native_desktop_platform_declaration, platform_aliases_match,
    verify_all_builtin_surfaces_conformance, web_html_platform_declaration,
    web_wasm_platform_declaration, world_session_platform_declaration,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn surface_strategy() -> impl Strategy<Value = BuiltinSurface> {
    (0usize..BuiltinSurface::ALL.len()).prop_map(|i| BuiltinSurface::ALL[i])
}

fn known_platform_label_strategy() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("web_html"),
        Just("roc-html"),
        Just("web_wasm"),
        Just("roc-web-wasm"),
        Just("cli_terminal"),
        Just("roc-stdio"),
        Just("roc-ssh"),
        Just("roc-telnet"),
        Just("gemini"),
        Just("roc-gemini"),
        Just("gopher"),
        Just("roc-gopher"),
        Just("world_session"),
        Just("roc-world"),
    ]
}

proptest! {
    #[test]
    fn prop_builtin_surface_parse_serde_and_alias_roundtrip(
        surface in surface_strategy(),
        unknown in "zzz_unknown_surface_[a-z]{1,8}",
    ) {
        prop_assert_eq!(BuiltinSurface::parse(surface.canonical_name()), Some(surface));
        prop_assert_eq!(BuiltinSurface::parse(surface.app_manifest_alias()), Some(surface));
        prop_assert_eq!(BuiltinSurface::parse(&unknown), None);

        let encoded = serde_json::to_string(&surface)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        prop_assert_eq!(&encoded, &format!("\"{}\"", surface.canonical_name()));
        let decoded: BuiltinSurface = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        prop_assert_eq!(decoded, surface);
    }

    #[test]
    fn prop_platform_aliases_match_symmetry_reflexivity_and_non_conflation(
        a in known_platform_label_strategy(),
        b in known_platform_label_strategy(),
        arbitrary in "[a-z][a-z0-9_-]{1,14}",
    ) {
        // Reflexivity on arbitrary strings.
        prop_assert!(platform_aliases_match(&arbitrary, &arbitrary));
        prop_assert!(platform_aliases_match(a, a));

        // Symmetry on all known labels.
        prop_assert_eq!(platform_aliases_match(a, b), platform_aliases_match(b, a));

        // Distinct CLI transport aliases never conflate with each other.
        prop_assert!(!platform_aliases_match("roc-ssh", "roc-telnet"));
        prop_assert!(!platform_aliases_match("roc-ssh", "roc-stdio"));
        prop_assert!(!platform_aliases_match("roc-telnet", "roc-stdio"));
        prop_assert!(platform_aliases_match("cli_terminal", "roc-ssh"));
        prop_assert!(platform_aliases_match("cli_terminal", "roc-telnet"));
        prop_assert!(platform_aliases_match("cli_terminal", "roc-stdio"));

        // Distinct surfaces' canonical names never match each other.
        for (i, s1) in BuiltinSurface::ALL.iter().enumerate() {
            prop_assert!(platform_aliases_match(s1.canonical_name(), s1.app_manifest_alias()));
            for (j, s2) in BuiltinSurface::ALL.iter().enumerate() {
                if i != j {
                    prop_assert!(!platform_aliases_match(s1.canonical_name(), s2.canonical_name()));
                }
            }
        }
    }

    #[test]
    fn prop_default_surface_identity_deterministic_and_pairwise_distinct(
        surface in surface_strategy(),
    ) {
        let id1 = default_surface_identity(surface);
        let id2 = default_surface_identity(surface);
        prop_assert_eq!(id1, id2);

        let all_ids: BTreeSet<[u8; 32]> = BuiltinSurface::ALL
            .iter()
            .map(|s| default_surface_identity(*s).0)
            .collect();
        prop_assert_eq!(all_ids.len(), BuiltinSurface::ALL.len());
    }

    #[test]
    fn prop_all_builtin_declarations_pass_validation_and_conformance(
        surface in surface_strategy(),
        epoch in 1u64..=10_000_000u64,
        issued_at in 1u64..=2_000_000_000u64,
    ) {
        let identity = default_surface_identity(surface);
        let decl = surface.declaration(identity, epoch, issued_at);

        prop_assert_eq!(validate_platform_declaration(&decl, None), Ok(()));
        prop_assert_eq!(validate_platform_declaration(&decl, Some(epoch - 1)), Ok(()));
        prop_assert!(validate_platform_declaration(&decl, Some(epoch)).is_err());

        prop_assert_eq!(decl.epoch, epoch);
        prop_assert_eq!(decl.issued_at, issued_at);
        prop_assert_eq!(decl.expires_at, None);
        prop_assert_eq!(decl.reserved_extensions.len(), RESERVED_EXTENSIONS.len());

        let report = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);
        prop_assert_eq!(report.failed, 0);
        prop_assert_eq!(report.passed, report.total);
    }

    #[test]
    fn prop_all_builtin_surface_declarations_and_verify_conformance_count(
        key_seed in any::<u8>(),
        epoch in 1u64..=1_000_000u64,
        issued_at in 1u64..=2_000_000_000u64,
    ) {
        let identity = ProviderIdentity([key_seed; 32]);
        let decls = all_builtin_surface_declarations(identity, epoch, issued_at);
        prop_assert_eq!(decls.len(), BuiltinSurface::ALL.len());

        let reports = verify_all_builtin_surfaces_conformance(
            identity,
            epoch,
            issued_at,
            &PROVIDER_REGISTRY,
        );
        prop_assert_eq!(reports.len(), BuiltinSurface::ALL.len());
        for report in &reports {
            prop_assert_eq!(report.failed, 0);
        }
    }

    #[test]
    fn prop_pure_surfaces_exclude_impure_capabilities(
        epoch in 1u64..=1_000_000u64,
        issued_at in 1u64..=2_000_000_000u64,
    ) {
        for surface in [BuiltinSurface::Gemini, BuiltinSurface::Gopher] {
            let decl = surface.declaration(default_surface_identity(surface), epoch, issued_at);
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

        let html_decl = BuiltinSurface::WebHtml.declaration(
            default_surface_identity(BuiltinSurface::WebHtml),
            epoch,
            issued_at,
        );
        for forbidden in ["http.fetch", "fs.sandbox.read", "fs.sandbox.write"] {
            prop_assert!(!html_decl.offered_capabilities.iter().any(|c| c == forbidden));
        }
    }

    #[test]
    fn prop_declaration_dispatch_matches_direct_constructors(
        surface in surface_strategy(),
        key_seed in any::<u8>(),
        epoch in any::<u64>(),
        issued_at in any::<u64>(),
    ) {
        let id = ProviderIdentity([key_seed; 32]);
        let dispatched = surface.declaration(id, epoch, issued_at);
        let direct = match surface {
            BuiltinSurface::WebHtml => web_html_platform_declaration(id, epoch, issued_at),
            BuiltinSurface::WebWasm => web_wasm_platform_declaration(id, epoch, issued_at),
            BuiltinSurface::CliTerminal => cli_terminal_platform_declaration(id, epoch, issued_at),
            BuiltinSurface::Gemini => gemini_surface_platform_declaration(id, epoch, issued_at),
            BuiltinSurface::Gopher => gopher_platform_declaration(id, epoch, issued_at),
            BuiltinSurface::WorldSession => world_session_platform_declaration(id, epoch, issued_at),
            BuiltinSurface::Bevy => bevy_platform_declaration(id, epoch, issued_at),
            BuiltinSurface::Godot => godot_platform_declaration(id, epoch, issued_at),
            BuiltinSurface::Android => android_platform_declaration(id, epoch, issued_at),
            BuiltinSurface::HwShell => hw_shell_platform_declaration(id, epoch, issued_at),
            BuiltinSurface::NativeDesktop => {
                native_desktop_platform_declaration(id, epoch, issued_at)
            }
        };
        prop_assert_eq!(dispatched, direct);
    }
}
