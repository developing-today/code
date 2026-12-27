//! Property-based tests for `id_worlds::world_terminal` (`DisplayMode`, `TerminalProfile`, `TextDelta`, `PresenterCounters`, `encode_kitty_graphics`, `encode_sixel`).

use id_worlds::world_terminal::{
    DisplayMode, MAX_GRAPHICS_PIXELS, PresentationTier, PresenterCounters, ProbeOutcome,
    TerminalProfile, TextDelta, encode_kitty_graphics, encode_sixel,
};
use proptest::prelude::*;

fn arb_profile() -> impl Strategy<Value = TerminalProfile> {
    (
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(
            |(
                cursor_position_report,
                indexed_color,
                kitty_graphics,
                sixel_graphics,
                synchronized_output,
                kitty_keyboard,
            )| TerminalProfile {
                cursor_position_report,
                indexed_color,
                kitty_graphics,
                sixel_graphics,
                synchronized_output,
                kitty_keyboard,
                ..TerminalProfile::default()
            },
        )
}

proptest! {
    #[test]
    fn display_mode_parse_name_roundtrip_and_unknown_rejection(unknown in "[a-zA-Z0-9_-]{1,20}") {
        for mode in [
            DisplayMode::Auto,
            DisplayMode::Alternate,
            DisplayMode::Primary,
            DisplayMode::Text,
        ] {
            prop_assert_eq!(DisplayMode::parse(mode.name()), Some(mode));
        }
        prop_assert!(DisplayMode::Auto.uses_alt_screen());
        prop_assert!(DisplayMode::Alternate.uses_alt_screen());
        prop_assert!(!DisplayMode::Primary.uses_alt_screen());
        prop_assert!(!DisplayMode::Text.uses_alt_screen());

        prop_assume!(!matches!(
            unknown.as_str(),
            "auto" | "alternate" | "primary" | "text"
        ));
        prop_assert_eq!(DisplayMode::parse(&unknown), None);
    }

    #[test]
    fn terminal_profile_tier_and_display_mode_rules(profile in arb_profile()) {
        let tier = profile.tier();
        if (profile.kitty_graphics || profile.sixel_graphics) && profile.synchronized_output {
            prop_assert_eq!(tier, PresentationTier::Tier1);
        } else if profile.cursor_position_report && profile.indexed_color {
            prop_assert_eq!(tier, PresentationTier::Tier2);
        } else {
            prop_assert_eq!(tier, PresentationTier::Tier3);
        }

        // `conflicted` is pub(crate) by design, so build the outcome from
        // the public default and assign the public fields (same value:
        // profile as given, empty replay, conflicted = false).
        let mut outcome = ProbeOutcome::default();
        outcome.profile = profile;
        outcome.replay = Vec::new();
        prop_assert_eq!(DisplayMode::Auto.tier(&outcome), outcome.tier());
        prop_assert_eq!(DisplayMode::Text.tier(&outcome), PresentationTier::Tier3);

        let expected_cursor = if tier == PresentationTier::Tier1 {
            PresentationTier::Tier1
        } else {
            PresentationTier::Tier2
        };
        prop_assert_eq!(DisplayMode::Alternate.tier(&outcome), expected_cursor);
        prop_assert_eq!(DisplayMode::Primary.tier(&outcome), expected_cursor);
    }

    #[test]
    fn text_delta_between_and_apply_exact_parity(
        prev in prop::collection::vec("[a-zA-Z0-9 _:-]{0,24}", 0..16),
        next in prop::collection::vec("[a-zA-Z0-9 _:-]{0,24}", 0..16),
    ) {
        let delta = TextDelta::between(&prev, &next);
        prop_assert_eq!(delta.apply(&prev), next.clone());
        prop_assert_eq!(delta.full, prev.is_empty());
        prop_assert_eq!(delta.line_count, next.len());

        let rendered = delta.render();
        let expected_crlf_count = delta.changed.len();
        prop_assert_eq!(rendered.matches("\r\n").count(), expected_crlf_count);
    }

    #[test]
    fn presenter_counters_accumulate_without_overflow(
        writes in prop::collection::vec((0usize..=65_536, any::<bool>()), 0..32),
    ) {
        let mut counters = PresenterCounters::default();
        let mut expected_bytes = 0u64;
        let mut expected_full = 0u64;
        for (bytes, full) in &writes {
            counters.record(*bytes, *full);
            expected_bytes = expected_bytes.saturating_add(*bytes as u64);
            if *full {
                expected_full = expected_full.saturating_add(1);
            }
        }
        prop_assert_eq!(counters.frames, writes.len() as u64);
        prop_assert_eq!(counters.full_render_frames, expected_full);
        prop_assert_eq!(counters.presenter_bytes, expected_bytes);
    }

    #[test]
    fn encode_kitty_graphics_valid_and_invalid_dimensions(
        width in 1usize..=16,
        height in 1usize..=16,
        r in any::<u8>(),
        g in any::<u8>(),
        b in any::<u8>(),
    ) {
        let rgb: Vec<u8> = (0..(width * height)).flat_map(|_| [r, g, b]).collect();
        let encoded = encode_kitty_graphics(&rgb, width, height)
            .ok_or_else(|| TestCaseError::fail("expected Some for valid RGB image"))?;
        prop_assert!(encoded.starts_with("\x1b_Ga=T,f=24,"));
        prop_assert!(encoded.ends_with("\x1b\\"));

        // Zero dimension or mis-sized buffer must return None.
        prop_assert_eq!(encode_kitty_graphics(&[], 0, height), None);
        prop_assert_eq!(encode_kitty_graphics(&rgb[..rgb.len() - 1], width, height), None);
        prop_assert_eq!(
            encode_kitty_graphics(&[0u8; 3], MAX_GRAPHICS_PIXELS + 1, 1),
            None
        );
    }

    #[test]
    fn encode_sixel_valid_palette_and_mis_sized_rejections(
        width in 1usize..=12,
        height in 1usize..=12,
        r in any::<u8>(),
        g in any::<u8>(),
        b in any::<u8>(),
    ) {
        let rgb: Vec<u8> = (0..(width * height)).flat_map(|_| [r, g, b]).collect();
        let encoded = encode_sixel(&rgb, width, height)
            .ok_or_else(|| TestCaseError::fail("expected Some for single-color Sixel image"))?;
        prop_assert!(encoded.starts_with("\x1bPq"));
        prop_assert!(encoded.ends_with("\x1b\\"));

        prop_assert_eq!(encode_sixel(&[], width, 0), None);
        prop_assert_eq!(encode_sixel(&rgb[..rgb.len() - 1], width, height), None);
    }
}
