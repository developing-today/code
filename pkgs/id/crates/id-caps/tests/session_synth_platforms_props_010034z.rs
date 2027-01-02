//! Property-based tests for `session_synth::platforms` surface invariants.
//!
//! Telemetry:
//! - Active Model: Gemini (generic runtime name)
//! - Run Timestamp: 2027-01-02T01:00:34Z / 2027-01-01T19:00:34-06:00
//! - Seed: Gemini|2027-01-02T01:00:34Z|2027-01-01T19:00:34-06:00
//! - Refs #4403, Refs #25105

use std::collections::BTreeSet;

use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformRefusal, RESERVED_EXTENSIONS, validate_platform_declaration,
};
use id_caps::session_synth::platforms::{
    BuiltinSurface, all_builtin_surface_declarations, default_surface_identity,
    platform_aliases_match, verify_all_builtin_surfaces_conformance,
};
use id_caps::world_caps::{CATALOG, PROVIDER_REGISTRY};
use proptest::prelude::*;

const KNOWN_SURFACE_IDENTIFIERS: [&str; 14] = [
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
];

fn arb_surface() -> impl Strategy<Value = BuiltinSurface> {
    prop::sample::select(BuiltinSurface::ALL.to_vec())
}

proptest! {
    #[test]
    fn builtin_surface_parse_and_serde_roundtrip(surface in arb_surface()) {
        prop_assert_eq!(BuiltinSurface::parse(surface.canonical_name()), Some(surface));
        prop_assert_eq!(BuiltinSurface::parse(surface.app_manifest_alias()), Some(surface));

        let Ok(encoded) = serde_json::to_string(&surface) else {
            return Err(TestCaseError::fail("BuiltinSurface failed to serialize"));
        };
        let expected_json = format!("\"{}\"", surface.canonical_name());
        prop_assert_eq!(&encoded, &expected_json);

        let Ok(decoded) = serde_json::from_str::<BuiltinSurface>(&encoded) else {
            return Err(TestCaseError::fail("BuiltinSurface failed to deserialize"));
        };
        prop_assert_eq!(decoded, surface);
    }

    #[test]
    fn builtin_surface_parse_rejects_unknown_identifiers(candidate in "[a-zA-Z0-9._-]{0,32}") {
        if KNOWN_SURFACE_IDENTIFIERS.contains(&candidate.as_str()) {
            prop_assert!(BuiltinSurface::parse(&candidate).is_some());
        } else {
            prop_assert_eq!(BuiltinSurface::parse(&candidate), None);
        }
    }

    #[test]
    fn platform_aliases_match_reflexive_symmetric_and_transport_isolated(
        a in prop_oneof![
            prop::sample::select(KNOWN_SURFACE_IDENTIFIERS.to_vec()).prop_map(str::to_owned),
            "[a-z0-9_-]{0,16}",
        ],
        b in prop_oneof![
            prop::sample::select(KNOWN_SURFACE_IDENTIFIERS.to_vec()).prop_map(str::to_owned),
            "[a-z0-9_-]{0,16}",
        ],
    ) {
        prop_assert!(platform_aliases_match(&a, &a));
        prop_assert_eq!(platform_aliases_match(&a, &b), platform_aliases_match(&b, &a));

        // Distinct CLI transport aliases bridge to `cli_terminal` but never conflate with each other.
        prop_assert!(platform_aliases_match("cli_terminal", "roc-stdio"));
        prop_assert!(platform_aliases_match("cli_terminal", "roc-ssh"));
        prop_assert!(platform_aliases_match("cli_terminal", "roc-telnet"));
        prop_assert!(!platform_aliases_match("roc-stdio", "roc-ssh"));
        prop_assert!(!platform_aliases_match("roc-stdio", "roc-telnet"));
        prop_assert!(!platform_aliases_match("roc-ssh", "roc-telnet"));
    }

    #[test]
    fn builtin_surface_declarations_validate_and_enforce_forward_epoch(
        surface in arb_surface(),
        epoch in 0u64..=1_000_000u64,
        issued_at in 0u64..=2_000_000_000u64,
    ) {
        let identity = default_surface_identity(surface);
        prop_assert_eq!(identity, default_surface_identity(surface));

        let decl = surface.declaration(identity, epoch, issued_at);
        prop_assert_eq!(decl.format_version, PLATFORM_FORMAT_VERSION);
        prop_assert_eq!(decl.epoch, epoch);
        prop_assert_eq!(decl.issued_at, issued_at);
        prop_assert_eq!(decl.expires_at, None);
        prop_assert_eq!(BuiltinSurface::parse(&decl.platform), Some(surface));
        prop_assert!(platform_aliases_match(&decl.platform, surface.canonical_name()));
        prop_assert_eq!(
            decl.reserved_extensions.iter().map(String::as_str).collect::<Vec<_>>(),
            RESERVED_EXTENSIONS.to_vec()
        );
        for cap in &decl.offered_capabilities {
            prop_assert!(
                CATALOG.contains(&cap.as_str()),
                "offered capability {cap} not in CATALOG"
            );
        }

        prop_assert!(validate_platform_declaration(&decl, None).is_ok());
        if epoch > 0 {
            prop_assert!(validate_platform_declaration(&decl, Some(epoch - 1)).is_ok());
        }
        prop_assert_eq!(
            validate_platform_declaration(&decl, Some(epoch)),
            Err(PlatformRefusal::EpochNotForward {
                previous: epoch,
                offered: epoch,
            })
        );
    }

    #[test]
    fn all_builtin_surfaces_conform_and_l1_pure_surfaces_exclude_forbidden_caps(
        epoch in 1u64..=10_000u64,
        issued_at in 1u64..=2_000_000_000u64,
    ) {
        let distinct_identities: BTreeSet<[u8; 32]> = BuiltinSurface::ALL
            .iter()
            .map(|surface| default_surface_identity(*surface).0)
            .collect();
        prop_assert_eq!(distinct_identities.len(), BuiltinSurface::ALL.len());

        let shared_identity = default_surface_identity(BuiltinSurface::WorldSession);
        let all_decls = all_builtin_surface_declarations(shared_identity, epoch, issued_at);
        prop_assert_eq!(all_decls.len(), BuiltinSurface::ALL.len());

        for (surface, decl) in BuiltinSurface::ALL.iter().zip(&all_decls) {
            prop_assert_eq!(decl, &surface.declaration(shared_identity, epoch, issued_at));
        }

        let reports =
            verify_all_builtin_surfaces_conformance(shared_identity, epoch, issued_at, &PROVIDER_REGISTRY);
        prop_assert_eq!(reports.len(), BuiltinSurface::ALL.len());
        for report in &reports {
            prop_assert_eq!(report.failed, 0);
            prop_assert!(report.all_passed());
        }

        // L1Pure surfaces (Gemini, Gopher) must never offer embed.slot, http.fetch,
        // fs.sandbox.*, or layout.inspect.*.
        for pure_surface in [BuiltinSurface::Gemini, BuiltinSurface::Gopher] {
            let decl = pure_surface.declaration(default_surface_identity(pure_surface), epoch, issued_at);
            for forbidden in ["embed.slot", "http.fetch", "fs.sandbox.read", "fs.sandbox.write"] {
                prop_assert!(
                    !decl.offered_capabilities.iter().any(|c| c == forbidden),
                    "L1Pure surface {:?} unexpectedly offered {forbidden}",
                    pure_surface
                );
            }
            prop_assert!(
                !decl
                    .offered_capabilities
                    .iter()
                    .any(|c| c.starts_with("layout.inspect.")),
                "L1Pure surface {:?} unexpectedly offered layout.inspect.*",
                pure_surface
            );
        }
    }
}
