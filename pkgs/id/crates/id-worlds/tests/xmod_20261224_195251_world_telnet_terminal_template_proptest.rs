//! Cross-module property-based tests for `world_telnet`, `world_terminal`,
//! and `world_template` (Run 20261224-195251, Refs #20785).

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::world_telnet::{
    DO, IAC, OPT_ECHO, OPT_NAWS, OPT_SGA, OPT_TTYPE, SB, SE, TTYPE_IS, TelnetClientState,
    TelnetSecurityPolicy, WILL, format_telnet_view, initial_iac_greeting, parse_iac_stream,
};
use id_worlds::world_template::{
    RoleDefinition, SourcedCredential, SourcedRole, SourcedUserDatum, TEMPLATE_FORMAT_VERSION,
    TemplateImportError, TemplateSource, export_template, import_template, retained_entries,
    stripped_entries,
};
use id_worlds::world_terminal::{
    DisplayMode, MAX_GRAPHICS_PIXELS, PresentationTier, PresenterCounters, ProbeOutcome,
    TerminalProfile, TextDelta, TierPresenter, encode_kitty_graphics, encode_sixel,
};
use proptest::prelude::*;

fn arb_terminal_profile() -> impl Strategy<Value = TerminalProfile> {
    // Nested tuples: proptest implements Strategy for tuples of up to 12
    // elements, and this profile has 14 fields.
    (
        (
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
        ),
        (
            any::<bool>(),
            proptest::option::of((1u16..=64, 1u16..=64)),
        ),
    )
        .prop_map(
            |(
                (
                    cursor_position_report,
                    indexed_color,
                    kitty_graphics,
                    sixel_graphics,
                    synchronized_output,
                    kitty_keyboard,
                    kitty_png,
                    kitty_rgba,
                    kitty_rgba_zlib,
                    kitty_unicode_placeholders,
                    mouse_sgr,
                    mouse_any_event,
                ),
                (mouse_pixels, cell_pixels),
            )| TerminalProfile {
                cursor_position_report,
                indexed_color,
                kitty_graphics,
                sixel_graphics,
                synchronized_output,
                kitty_keyboard,
                kitty_png,
                kitty_rgba,
                kitty_rgba_zlib,
                kitty_unicode_placeholders,
                mouse_sgr,
                mouse_any_event,
                mouse_pixels,
                cell_pixels,
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn telnet_security_policy_and_iac_stream_invariants(
        allow_overlay in any::<bool>(),
        octet_a in 1u8..=223u8,
        octet_b in any::<u8>(),
        octet_c in any::<u8>(),
        octet_d in any::<u8>(),
        width in 1u16..=400u16,
        height in 1u16..=120u16,
        ttype in "[a-z0-9_-]{1,24}",
        payload in proptest::collection::vec(0x20u8..=0x7eu8, 0..32),
        line_mode in any::<bool>(),
    ) {
        let policy = TelnetSecurityPolicy {
            allow_encrypted_overlay_plaintext: allow_overlay,
        };
        prop_assert!(policy.check_peer(IpAddr::V4(Ipv4Addr::LOCALHOST)).is_ok());
        prop_assert!(policy.check_peer(IpAddr::V6(Ipv6Addr::LOCALHOST)).is_ok());

        let v4 = IpAddr::V4(Ipv4Addr::new(octet_a, octet_b, octet_c, octet_d));
        if v4.is_loopback() || allow_overlay {
            prop_assert!(policy.check_peer(v4).is_ok());
        } else {
            prop_assert!(policy.check_peer(v4).is_err());
        }

        let greeting = initial_iac_greeting(line_mode);
        prop_assert!(greeting.starts_with(&[IAC]));
        if line_mode {
            prop_assert_eq!(greeting, vec![IAC, DO, OPT_NAWS, IAC, DO, OPT_TTYPE]);
        } else {
            prop_assert_eq!(
                greeting,
                vec![IAC, WILL, OPT_ECHO, IAC, WILL, OPT_SGA, IAC, DO, OPT_NAWS, IAC, DO, OPT_TTYPE]
            );
        }

        let mut stream = Vec::new();
        stream.extend_from_slice(&[IAC, SB, OPT_NAWS]);
        for b in width.to_be_bytes().into_iter().chain(height.to_be_bytes()) {
            stream.push(b);
            if b == IAC {
                stream.push(IAC);
            }
        }
        stream.extend_from_slice(&[IAC, SE]);
        stream.extend_from_slice(&[IAC, SB, OPT_TTYPE, TTYPE_IS]);
        stream.extend_from_slice(ttype.as_bytes());
        stream.extend_from_slice(&[IAC, SE]);
        stream.extend_from_slice(&[IAC, IAC]);
        stream.extend_from_slice(&payload);

        let mut state = TelnetClientState::default();
        let parsed = parse_iac_stream(&stream, &mut state);
        // NAWS dimensions are clamped on current main (width to 240,
        // height to 100; see `world_telnet`'s own
        // `naws_subnegotiation_clamps_dimensions_and_ignores_zero` proptest).
        prop_assert_eq!(state.width, width.min(240));
        prop_assert_eq!(state.height, height.min(100));
        prop_assert_eq!(state.ttype.as_deref(), Some(ttype.as_str()));

        let mut expected = vec![IAC];
        expected.extend_from_slice(&payload);
        prop_assert_eq!(parsed, expected);

        let raw_view = format!("\x1b[31m{}\x1b[0m\nsecond line", ttype);
        let formatted = format_telnet_view(&raw_view, true);
        prop_assert!(!formatted.as_bytes().contains(&0x1b));
        prop_assert!(formatted.ends_with("\r\n"));
    }

    #[test]
    fn terminal_profile_display_mode_tier_monotonicity(
        profile in arb_terminal_profile(),
        unknown in "[A-Z0-9_]{1,16}",
        bytes in any::<u32>(),
        full in any::<bool>(),
    ) {
        for mode in [
            DisplayMode::Auto,
            DisplayMode::Alternate,
            DisplayMode::Primary,
            DisplayMode::Text,
        ] {
            prop_assert_eq!(DisplayMode::parse(mode.name()), Some(mode));
        }
        prop_assert_eq!(DisplayMode::parse(&unknown), None);

        // ProbeOutcome has a pub(crate) field on current main, so struct
        // update syntax is unavailable externally; assign the public fields
        // on a default instead (same value: conflicted defaults to false).
        let mut outcome = ProbeOutcome::default();
        outcome.profile = profile;
        outcome.replay = Vec::new();
        let outcome = outcome;
        prop_assert_eq!(DisplayMode::Text.tier(&outcome), PresentationTier::Tier3);
        prop_assert_eq!(DisplayMode::Auto.tier(&outcome), profile.tier());
        prop_assert_ne!(DisplayMode::Alternate.tier(&outcome), PresentationTier::Tier3);
        prop_assert_ne!(DisplayMode::Primary.tier(&outcome), PresentationTier::Tier3);

        if profile.tier() == PresentationTier::Tier1 {
            prop_assert_eq!(DisplayMode::Alternate.tier(&outcome), PresentationTier::Tier1);
            prop_assert_eq!(DisplayMode::Primary.tier(&outcome), PresentationTier::Tier1);
        } else {
            prop_assert_eq!(DisplayMode::Alternate.tier(&outcome), PresentationTier::Tier2);
            prop_assert_eq!(DisplayMode::Primary.tier(&outcome), PresentationTier::Tier2);
        }

        let mut counters = PresenterCounters {
            frames: u64::MAX - 1,
            full_render_frames: u64::MAX - 1,
            presenter_bytes: u64::MAX - 10,
        };
        counters.record(bytes as usize, full);
        counters.record(bytes as usize, full);
        prop_assert_eq!(counters.frames, u64::MAX);
        if full {
            prop_assert_eq!(counters.full_render_frames, u64::MAX);
        }
    }

    #[test]
    fn text_delta_between_apply_roundtrip_and_presenter_parity(
        previous in proptest::collection::vec("[a-z0-9 _-]{0,32}", 0..16),
        next in proptest::collection::vec("[a-z0-9 _-]{0,32}", 0..16),
    ) {
        let delta = TextDelta::between(&previous, &next);
        prop_assert_eq!(delta.apply(&previous), next.clone());
        prop_assert_eq!(delta.full, previous.is_empty());

        for pair in delta.changed.windows(2) {
            prop_assert!(pair[0].0 < pair[1].0);
        }
        for (idx, _) in &delta.changed {
            prop_assert!(*idx < next.len());
        }
        if delta.is_empty() {
            prop_assert!(delta.render().is_empty());
        }

        let mut presenter = TierPresenter::for_mode(TerminalProfile::default(), DisplayMode::Text);
        let d1 = presenter.render_text_delta(&previous);
        prop_assert_eq!(d1.apply(&[]), previous.clone());
        let d2 = presenter.render_text_delta(&next);
        prop_assert_eq!(d2.apply(&previous), next.clone());
        presenter.invalidate();
        let d3 = presenter.render_text_delta(&next);
        prop_assert!(d3.full);
        prop_assert_eq!(d3.apply(&[]), next);
    }

    #[test]
    fn graphics_encoders_reject_malformed_and_oversized_buffers(
        width in 1usize..=8usize,
        height in 1usize..=8usize,
        fill in any::<u8>(),
    ) {
        prop_assert!(encode_kitty_graphics(&[], 0, height).is_none());
        prop_assert!(encode_kitty_graphics(&[], width, 0).is_none());
        prop_assert!(encode_sixel(&[], 0, height).is_none());
        prop_assert!(encode_sixel(&[], width, 0).is_none());

        let exact = width * height * 3;
        let short = vec![fill; exact - 1];
        prop_assert!(encode_kitty_graphics(&short, width, height).is_none());
        prop_assert!(encode_sixel(&short, width, height).is_none());

        let oversized_side = MAX_GRAPHICS_PIXELS + 1;
        prop_assert!(encode_kitty_graphics(&short, oversized_side, 1).is_none());
        prop_assert!(encode_sixel(&short, oversized_side, 1).is_none());

        let valid = vec![fill; exact];
        let kitty = encode_kitty_graphics(&valid, width, height);
        let sixel = encode_sixel(&valid, width, height);
        prop_assert!(kitty.as_deref().is_some_and(|s| s.starts_with("\x1b_G") && s.ends_with("\x1b\\")));
        prop_assert!(sixel.as_deref().is_some_and(|s| s.starts_with("\x1bPq") && s.ends_with("\x1b\\")));
    }

    #[test]
    fn template_export_import_strips_identity_and_preserves_state(
        role_names in proptest::collection::btree_set("[a-z]{3,10}", 1..4),
        state_pairs in proptest::collection::btree_map("[a-z]{3,10}", "[a-z0-9]{1,12}", 0..4),
        secret_tok in "[A-Z0-9]{8,16}",
        member_tok in "[A-Z0-9]{8,16}",
        datum_tok in "[A-Z0-9]{8,16}",
        grant_tok in "[A-Z0-9]{8,16}",
        world_id in "[a-z0-9_-]{3,16}",
    ) {
        let program = ProgramIdentity {
            author: "a".repeat(64),
            name: "demo".to_owned(),
            version: 1,
            content_hash: "b".repeat(64),
        };
        let roles: Vec<SourcedRole> = role_names
            .iter()
            .map(|name| SourcedRole {
                definition: RoleDefinition {
                    name: name.clone(),
                    description: "role desc".to_owned(),
                },
                members: vec![format!("MBR_{member_tok}")],
            })
            .collect();
        let source = TemplateSource {
            programs: vec![program.clone()],
            roles,
            credentials: vec![SourcedCredential {
                id: format!("CRED_{secret_tok}"),
                secret: format!("SEC_{secret_tok}"),
            }],
            per_user_data: vec![SourcedUserDatum {
                owner: format!("OWN_{datum_tok}"),
                key: format!("KEY_{datum_tok}"),
                value: format!("VAL_{datum_tok}"),
            }],
            grants: vec![format!("GRT_{grant_tok}")],
            state: state_pairs.clone(),
        };

        let bundle = match export_template(&source) {
            Ok(b) => b,
            Err(e) => return Err(TestCaseError::fail(format!("export failed: {e}"))),
        };
        prop_assert_eq!(bundle.manifest.format, TEMPLATE_FORMAT_VERSION);
        prop_assert_eq!(bundle.manifest.stripped.clone(), stripped_entries(&source));
        prop_assert_eq!(bundle.manifest.retained.clone(), retained_entries(&source));

        let json = match serde_json::to_string(&bundle) {
            Ok(s) => s,
            Err(e) => return Err(TestCaseError::fail(format!("serialize failed: {e}"))),
        };
        prop_assert!(!json.contains(&format!("MBR_{}", member_tok)), "assertion failed");
        prop_assert!(!json.contains(&format!("SEC_{}", secret_tok)), "assertion failed");
        prop_assert!(!json.contains(&format!("VAL_{}", datum_tok)), "assertion failed");
        prop_assert!(!json.contains(&format!("GRT_{}", grant_tok)), "assertion failed");

        let decoded: id_worlds::world_template::TemplateBundle = match serde_json::from_str(&json) {
            Ok(b) => b,
            Err(e) => return Err(TestCaseError::fail(format!("deserialize failed: {e}"))),
        };
        prop_assert_eq!(decoded.clone(), bundle);

        let err = import_template(&decoded, "", &[]);
        prop_assert!(matches!(err, Err(TemplateImportError::EmptyWorldId)));
        if let Err(e) = err {
            prop_assert_eq!(e.check(), "world_id");
        }

        let imported = match import_template(&decoded, &world_id, &[]) {
            Ok(imp) => imp,
            Err(e) => return Err(TestCaseError::fail(format!("import failed: {e}"))),
        };
        prop_assert_eq!(imported.world_id, world_id);
        prop_assert_eq!(imported.state, state_pairs);
        prop_assert!(imported.installs.is_empty());
        prop_assert_eq!(imported.gaps, vec![program]);
    }
}
