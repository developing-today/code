//! Property-based tests for `chat_anchor_render` and `world_terminal` (Refs #20785).

use id_store::chat_anchor::LinkState;
use id_worlds::chat_anchor_render::render_anchor_header;
use id_worlds::world_terminal::{DisplayMode, PresentationTier, ProbeOutcome, TerminalProfile};
use proptest::prelude::*;

fn arb_link_state() -> impl Strategy<Value = LinkState> {
    prop_oneof![
        Just(LinkState::Current),
        Just(LinkState::Relocated),
        Just(LinkState::Disputed),
        Just(LinkState::Tombstoned),
        Just(LinkState::Unbound),
    ]
}

fn arb_display_mode() -> impl Strategy<Value = DisplayMode> {
    prop_oneof![
        Just(DisplayMode::Auto),
        Just(DisplayMode::Alternate),
        Just(DisplayMode::Primary),
        Just(DisplayMode::Text),
    ]
}

fn arb_terminal_profile() -> impl Strategy<Value = TerminalProfile> {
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
        prop::option::of((1u16..=64, 1u16..=64)),
    )
        .prop_map(
            |(
                cursor_position_report,
                indexed_color,
                kitty_graphics,
                sixel_graphics,
                synchronized_output,
                kitty_keyboard,
                mouse_sgr,
                mouse_any_event,
                mouse_pixels,
                cell_pixels,
            )| TerminalProfile {
                cursor_position_report,
                indexed_color,
                kitty_graphics,
                sixel_graphics,
                synchronized_output,
                kitty_keyboard,
                kitty_png: false,
                kitty_rgba: false,
                kitty_rgba_zlib: false,
                kitty_unicode_placeholders: false,
                mouse_sgr,
                mouse_any_event,
                mouse_pixels,
                cell_pixels,
            },
        )
}

proptest! {
    #[test]
    fn chat_anchor_render_state_and_sanitization_invariants(
        target_id in "[a-z0-9_-]{1,24}",
        relation in "[a-z_]{1,16}",
        state in arb_link_state(),
        surface in prop::option::of(r"[a-zA-Z0-9 \n\r\t\x1b]{0,32}"),
        part_label in prop::option::of(r"[a-zA-Z0-9 \n\r\t]{0,24}"),
        fragment in prop::option::of("[a-z0-9_=-]{1,16}"),
    ) {
        let rendered = render_anchor_header(
            &target_id,
            &relation,
            state,
            surface.as_deref(),
            part_label.as_deref(),
            fragment.as_deref(),
        );

        if state == LinkState::Unbound {
            prop_assert!(rendered.is_none());
            return Ok(());
        }

        let header = rendered
            .ok_or_else(|| TestCaseError::fail("non-unbound state must render a header"))?;
        prop_assert!(!header.chars().any(char::is_control));

        let expected_ref = match fragment.as_deref() {
            Some(frag) => format!("id://{target_id}#{frag}"),
            None => format!("id://{target_id}"),
        };
        prop_assert!(header.contains(&expected_ref));
        prop_assert!(header.contains(&format!("({})", relation)), "assertion failed");

        match state {
            LinkState::Tombstoned => {
                prop_assert!(header.starts_with(&format!("anchored: [deleted]({})", expected_ref)), "assertion failed");
                prop_assert!(header.ends_with(" [tombstoned]"));
            }
            LinkState::Disputed => {
                prop_assert!(header.ends_with(" [disputed]"));
                if surface.is_none() {
                    prop_assert!(header.starts_with(&format!("anchored: {} ", expected_ref)), "assertion failed");
                }
            }
            LinkState::Current | LinkState::Relocated => {
                prop_assert!(!header.ends_with(" [disputed]"));
                prop_assert!(!header.ends_with(" [tombstoned]"));
                if surface.is_none() {
                    prop_assert_eq!(header, format!("anchored: {expected_ref} ({relation})"));
                }
            }
            LinkState::Unbound => unreachable!(),
        }
    }

    #[test]
    fn terminal_profile_tier_precedence_and_orthogonality(
        profile in arb_terminal_profile(),
        flip_keyboard in any::<bool>(),
        flip_mouse_sgr in any::<bool>(),
    ) {
        let expected = if (profile.kitty_graphics || profile.sixel_graphics)
            && profile.synchronized_output
        {
            PresentationTier::Tier1
        } else if profile.cursor_position_report && profile.indexed_color {
            PresentationTier::Tier2
        } else {
            PresentationTier::Tier3
        };
        prop_assert_eq!(profile.tier(), expected);

        // Keyboard and mouse capabilities must never change visual presentation tier.
        let mut mutated = profile;
        mutated.kitty_keyboard ^= flip_keyboard;
        mutated.mouse_sgr ^= flip_mouse_sgr;
        prop_assert_eq!(mutated.tier(), expected);
    }

    #[test]
    fn display_mode_parse_roundtrip_and_tier_override_invariants(
        mode in arb_display_mode(),
        profile in arb_terminal_profile(),
        unknown in "[a-zA-Z0-9_-]{1,16}".prop_filter(
            "not a valid display mode",
            |s| !matches!(s.as_str(), "auto" | "alternate" | "primary" | "text"),
        ),
    ) {
        prop_assert_eq!(DisplayMode::parse(mode.name()), Some(mode));
        prop_assert_eq!(DisplayMode::parse(&unknown), None);
        prop_assert_eq!(
            mode.uses_alt_screen(),
            matches!(mode, DisplayMode::Auto | DisplayMode::Alternate)
        );

        // `ProbeOutcome::conflicted` is crate-private, so build the
        // default (non-conflicted) outcome and set the public fields.
        let mut outcome = ProbeOutcome::default();
        outcome.profile = profile;
        outcome.replay = Vec::new();
        let resolved = mode.tier(&outcome);
        match mode {
            DisplayMode::Auto => prop_assert_eq!(resolved, outcome.tier()),
            DisplayMode::Text => prop_assert_eq!(resolved, PresentationTier::Tier3),
            DisplayMode::Alternate | DisplayMode::Primary => {
                if profile.tier() == PresentationTier::Tier1 {
                    prop_assert_eq!(resolved, PresentationTier::Tier1);
                } else {
                    prop_assert_eq!(resolved, PresentationTier::Tier2);
                }
            }
        }
    }
}
