//! Contract tests pinning `id_caps::session_synth::platforms` built-in surface
//! declarations, alias resolution, deterministic identities, and conformance
//! against `PROVIDER_REGISTRY`.
//!
//! Drift-check anchor: `WANTS_PROTOCOL.md` (`## 2. Enforced Limits`) vs
//! `pkgs/id/crates/id-caps/src/session_synth/platforms.rs`.
//!
//! Refs #20792, #20785, #28216.

use std::collections::BTreeSet;

use id_caps::declaration::ContractVersion;
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, RESERVED_EXTENSIONS, validate_platform_declaration,
};
use id_caps::session_synth::platforms::{
    android_platform_declaration, bevy_platform_declaration, godot_platform_declaration,
    hw_shell_platform_declaration, native_desktop_platform_declaration,
};
use id_caps::session_synth::{
    BuiltinSurface, all_builtin_surface_declarations, cli_terminal_platform_declaration,
    default_surface_identity, gemini_surface_platform_declaration, gopher_platform_declaration,
    platform_aliases_match, verify_all_builtin_surfaces_conformance, web_html_platform_declaration,
    web_wasm_platform_declaration, world_session_platform_declaration,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

#[test]
fn builtin_surface_all_canonical_names_and_manifest_aliases_are_bijective() {
    let expected = [
        (BuiltinSurface::WebHtml, "web_html", "roc-html"),
        (BuiltinSurface::WebWasm, "web_wasm", "roc-web-wasm"),
        (BuiltinSurface::CliTerminal, "cli_terminal", "roc-stdio"),
        (BuiltinSurface::Gemini, "gemini", "roc-gemini"),
        (BuiltinSurface::Gopher, "gopher", "roc-gopher"),
        (BuiltinSurface::WorldSession, "world_session", "roc-world"),
        (BuiltinSurface::Bevy, "bevy", "id-bevy-presenter"),
        (BuiltinSurface::Godot, "godot", "id-godot-presenter"),
        (BuiltinSurface::Android, "android", "id-android-launchpad"),
        (BuiltinSurface::HwShell, "hw_shell", "id-hw-shell"),
        (
            BuiltinSurface::NativeDesktop,
            "native_desktop",
            "id-native-shell",
        ),
    ];

    assert_eq!(BuiltinSurface::ALL.len(), expected.len());

    let mut canonical_seen = BTreeSet::new();
    let mut alias_seen = BTreeSet::new();

    for (surface, (exp_surface, exp_canonical, exp_alias)) in
        BuiltinSurface::ALL.iter().zip(expected.iter())
    {
        assert_eq!(*surface, *exp_surface);
        assert_eq!(surface.canonical_name(), *exp_canonical);
        assert_eq!(surface.app_manifest_alias(), *exp_alias);
        assert!(canonical_seen.insert(surface.canonical_name()));
        assert!(alias_seen.insert(surface.app_manifest_alias()));
        assert_eq!(BuiltinSurface::parse(exp_canonical), Some(*surface));
        assert_eq!(BuiltinSurface::parse(exp_alias), Some(*surface));
    }

    assert_eq!(
        BuiltinSurface::parse("roc-ssh"),
        Some(BuiltinSurface::CliTerminal)
    );
    assert_eq!(
        BuiltinSurface::parse("roc-telnet"),
        Some(BuiltinSurface::CliTerminal)
    );
    assert_eq!(BuiltinSurface::parse(""), None);
    assert_eq!(BuiltinSurface::parse("unknown_surface"), None);
    assert_eq!(BuiltinSurface::parse("WEB_HTML"), None);
}

#[test]
fn platform_aliases_match_bridges_canonical_pairs_without_conflating_transports() {
    for surface in BuiltinSurface::ALL {
        let canonical = surface.canonical_name();
        let alias = surface.app_manifest_alias();

        assert!(platform_aliases_match(canonical, canonical));
        assert!(platform_aliases_match(alias, alias));
        assert!(platform_aliases_match(canonical, alias));
        assert!(platform_aliases_match(alias, canonical));
    }

    // CLI transport aliases bridge to `cli_terminal` without conflating distinct transports.
    assert!(platform_aliases_match("cli_terminal", "roc-ssh"));
    assert!(platform_aliases_match("roc-ssh", "cli_terminal"));
    assert!(platform_aliases_match("cli_terminal", "roc-telnet"));
    assert!(platform_aliases_match("roc-telnet", "cli_terminal"));

    assert!(!platform_aliases_match("roc-ssh", "roc-telnet"));
    assert!(!platform_aliases_match("roc-telnet", "roc-ssh"));
    assert!(!platform_aliases_match("roc-ssh", "roc-stdio"));
    assert!(!platform_aliases_match("roc-stdio", "roc-telnet"));

    // Cross-surface pairs never match.
    assert!(!platform_aliases_match("web_html", "web_wasm"));
    assert!(!platform_aliases_match("roc-gemini", "gopher"));
    assert!(!platform_aliases_match("cli_terminal", "world_session"));
    assert!(!platform_aliases_match("unknown_a", "unknown_b"));
    assert!(platform_aliases_match("custom-platform", "custom-platform"));
}

#[test]
fn default_surface_identity_is_deterministic_non_zero_and_distinct() {
    let mut seen = BTreeSet::new();

    for surface in BuiltinSurface::ALL {
        let id_first = default_surface_identity(surface);
        let id_second = default_surface_identity(surface);

        assert_eq!(id_first, id_second);
        assert_ne!(id_first.0, [0_u8; 32]);
        assert!(seen.insert(id_first.0));
    }

    assert_eq!(seen.len(), BuiltinSurface::ALL.len());
}

#[test]
fn surface_declarations_match_standalone_constructors_and_platform_strings() {
    let identity = default_surface_identity(BuiltinSurface::WebHtml);
    let epoch = 7_u64;
    let issued_at = 1_700_000_000_u64;

    let standalone = [
        (
            BuiltinSurface::WebHtml,
            web_html_platform_declaration(identity, epoch, issued_at),
            "web_html",
            8_usize,
        ),
        (
            BuiltinSurface::WebWasm,
            web_wasm_platform_declaration(identity, epoch, issued_at),
            "web_wasm",
            22_usize,
        ),
        (
            BuiltinSurface::CliTerminal,
            cli_terminal_platform_declaration(identity, epoch, issued_at),
            "cli_terminal",
            37_usize,
        ),
        (
            BuiltinSurface::Gemini,
            gemini_surface_platform_declaration(identity, epoch, issued_at),
            "roc-gemini",
            5_usize,
        ),
        (
            BuiltinSurface::Gopher,
            gopher_platform_declaration(identity, epoch, issued_at),
            "gopher",
            5_usize,
        ),
        (
            BuiltinSurface::WorldSession,
            world_session_platform_declaration(identity, epoch, issued_at),
            "world_session",
            38_usize,
        ),
        (
            BuiltinSurface::Bevy,
            bevy_platform_declaration(identity, epoch, issued_at),
            "bevy",
            3_usize,
        ),
        (
            BuiltinSurface::Godot,
            godot_platform_declaration(identity, epoch, issued_at),
            "godot",
            5_usize,
        ),
        (
            BuiltinSurface::Android,
            android_platform_declaration(identity, epoch, issued_at),
            "android",
            7_usize,
        ),
        (
            BuiltinSurface::HwShell,
            hw_shell_platform_declaration(identity, epoch, issued_at),
            "hw_shell",
            3_usize,
        ),
        (
            BuiltinSurface::NativeDesktop,
            native_desktop_platform_declaration(identity, epoch, issued_at),
            "native_desktop",
            8_usize,
        ),
    ];

    let all = all_builtin_surface_declarations(identity, epoch, issued_at);
    assert_eq!(all.len(), standalone.len());

    let expected_reserved: Vec<String> = RESERVED_EXTENSIONS
        .iter()
        .map(|ext| String::from(*ext))
        .collect();

    for ((surface, direct, expected_platform, expected_cap_count), from_all) in
        standalone.iter().zip(all.iter())
    {
        let via_method = surface.declaration(identity, epoch, issued_at);
        assert_eq!(*direct, via_method);
        assert_eq!(*direct, *from_all);

        assert_eq!(direct.format_version, PLATFORM_FORMAT_VERSION);
        assert_eq!(direct.platform, *expected_platform);
        assert_eq!(direct.identity, identity);
        assert_eq!(direct.epoch, epoch);
        assert_eq!(direct.version, ContractVersion { major: 1, minor: 0 });
        assert_eq!(direct.issued_at, issued_at);
        assert_eq!(direct.expires_at, None);
        assert_eq!(direct.reserved_extensions, expected_reserved);
        assert_eq!(direct.offered_capabilities.len(), *expected_cap_count);

        // No duplicate offered capabilities and every declaration validates cleanly.
        let unique_caps: BTreeSet<&str> = direct
            .offered_capabilities
            .iter()
            .map(String::as_str)
            .collect();
        assert_eq!(unique_caps.len(), direct.offered_capabilities.len());
        assert!(validate_platform_declaration(direct, None).is_ok());
    }
}

#[test]
fn builtin_surface_capability_ceilings_and_strict_exclusions_hold() {
    let identity = default_surface_identity(BuiltinSurface::Gemini);
    let epoch = 1_u64;
    let issued_at = 1_700_000_000_u64;

    let web_html = web_html_platform_declaration(identity, epoch, issued_at);
    let web_wasm = web_wasm_platform_declaration(identity, epoch, issued_at);
    let cli = cli_terminal_platform_declaration(identity, epoch, issued_at);
    let gemini = gemini_surface_platform_declaration(identity, epoch, issued_at);
    let gopher = gopher_platform_declaration(identity, epoch, issued_at);
    let world = world_session_platform_declaration(identity, epoch, issued_at);

    let has = |caps: &[String], name: &str| caps.iter().any(|c| c == name);

    // Gemini and Gopher are strictly L1Pure with identical 5-cap sets.
    assert_eq!(gemini.offered_capabilities, gopher.offered_capabilities);
    for required in ["Ui", "Line", "RocJson", "RocText", "layout.self"] {
        assert!(has(&gemini.offered_capabilities, required));
    }
    for forbidden in [
        "embed.slot",
        "http.fetch",
        "fs.sandbox.read",
        "fs.sandbox.write",
        "layout.inspect.tree",
    ] {
        assert!(!has(&gemini.offered_capabilities, forbidden));
        assert!(!has(&gopher.offered_capabilities, forbidden));
    }

    // WebHtml adds embed.slot + form.present/result but forbids network/fs/layout.inspect.
    assert!(has(&web_html.offered_capabilities, "embed.slot"));
    assert!(has(&web_html.offered_capabilities, "form.present"));
    assert!(has(&web_html.offered_capabilities, "form.result"));
    for forbidden in ["http.fetch", "fs.sandbox.read", "fs.sandbox.write"] {
        assert!(!has(&web_html.offered_capabilities, forbidden));
    }
    assert!(
        !web_html
            .offered_capabilities
            .iter()
            .any(|c| c.starts_with("layout.inspect."))
    );

    // WebWasm is a strict superset of WebHtml with clipboard + time + random.
    for cap in &web_html.offered_capabilities {
        assert!(has(&web_wasm.offered_capabilities, cap));
    }
    assert!(has(&web_wasm.offered_capabilities, "clipboard.read"));
    assert!(has(&web_wasm.offered_capabilities, "clipboard.write"));

    // CliTerminal exposes http.fetch and fs.sandbox.* but omits embed.slot and clipboard.*.
    assert!(has(&cli.offered_capabilities, "http.fetch"));
    assert!(has(&cli.offered_capabilities, "fs.sandbox.read"));
    assert!(has(&cli.offered_capabilities, "fs.sandbox.write"));
    assert!(!has(&cli.offered_capabilities, "embed.slot"));
    assert!(!has(&cli.offered_capabilities, "clipboard.read"));
    assert!(!has(&cli.offered_capabilities, "clipboard.write"));

    // WorldSession is CliTerminal plus embed.slot.
    for cap in &cli.offered_capabilities {
        assert!(has(&world.offered_capabilities, cap));
    }
    assert!(has(&world.offered_capabilities, "embed.slot"));
    assert_eq!(
        world.offered_capabilities.len(),
        cli.offered_capabilities.len() + 1
    );
}

#[test]
fn verify_all_builtin_surfaces_conformance_passes_with_zero_failures() {
    let identity = default_surface_identity(BuiltinSurface::WorldSession);
    let reports =
        verify_all_builtin_surfaces_conformance(identity, 1, 1_700_000_000, &PROVIDER_REGISTRY);

    assert_eq!(reports.len(), BuiltinSurface::ALL.len());
    for report in &reports {
        assert_eq!(report.failed, 0);
        assert!(report.passed > 0);
    }
}
