//! Property-based tests for `id_worlds::world_terminal` `TextDelta`
//! round-trips, `DisplayMode` parsing and tier bounds, and Kitty/Sixel
//! graphics encoder framing and bounds checks.

#![forbid(unsafe_code)]

use id_worlds::world_terminal::{
    DisplayMode, MAX_GRAPHICS_PIXELS, MAX_SIXEL_COLORS, PresentationTier, ProbeOutcome,
    TerminalProfile, TextDelta, encode_kitty_graphics, encode_sixel,
};
use proptest::prelude::*;

fn line_vec() -> impl Strategy<Value = Vec<String>> {
    prop::collection::vec("[ -~]{0,24}", 0..10)
}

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
            |(cpr, indexed, kitty, sixel, sync, kb)| TerminalProfile {
                cursor_position_report: cpr,
                indexed_color: indexed,
                kitty_graphics: kitty,
                sixel_graphics: sixel,
                synchronized_output: sync,
                kitty_keyboard: kb,
                ..TerminalProfile::default()
            },
        )
}

proptest! {
    #[test]
    fn text_delta_between_apply_roundtrips_and_render_matches_changed(
        prev in line_vec(),
        next in line_vec(),
    ) {
        let delta = TextDelta::between(&prev, &next);
        prop_assert_eq!(delta.apply(&prev), next.clone());
        prop_assert_eq!(delta.line_count, next.len());
        prop_assert_eq!(delta.full, prev.is_empty());

        let rendered = delta.render();
        if delta.is_empty() {
            prop_assert!(rendered.is_empty());
        } else {
            prop_assert!(rendered.ends_with("\r\n"));
            let expected_crlfs = delta.changed.len();
            prop_assert_eq!(rendered.matches("\r\n").count(), expected_crlfs);
        }

        let same = TextDelta::between(&prev, &prev);
        prop_assert!(same.is_empty());
        prop_assert_eq!(same.apply(&prev), prev);
        prop_assert!(same.render().is_empty());
    }

    #[test]
    fn display_mode_parse_roundtrip_and_tier_guarantees(
        profile in arb_profile(),
        unknown in "[a-z]{5,12}".prop_filter("not a known mode", |s| {
            !matches!(s.as_str(), "auto" | "alternate" | "primary" | "text")
        }),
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

        let outcome = ProbeOutcome {
            profile,
            replay: Vec::new(),
            ..ProbeOutcome::default()
        };
        prop_assert_eq!(DisplayMode::Text.tier(&outcome), PresentationTier::Tier3);
        prop_assert_eq!(DisplayMode::Auto.tier(&outcome), outcome.tier());

        for cursor_mode in [DisplayMode::Alternate, DisplayMode::Primary] {
            let tier = cursor_mode.tier(&outcome);
            prop_assert_ne!(tier, PresentationTier::Tier3);
            if profile.tier() == PresentationTier::Tier1 {
                prop_assert_eq!(tier, PresentationTier::Tier1);
            } else {
                prop_assert_eq!(tier, PresentationTier::Tier2);
            }
        }
    }

    #[test]
    fn encode_kitty_graphics_framing_and_bounds(
        width in 1usize..=8,
        height in 1usize..=8,
        fill in any::<u8>(),
    ) {
        let len = width.saturating_mul(height).saturating_mul(3);
        let rgb = vec![fill; len];
        let Some(encoded) = encode_kitty_graphics(&rgb, width, height) else {
            return Err(TestCaseError::fail("valid RGB image rejected by encode_kitty_graphics"));
        };
        let expected_prefix = format!("\x1b_Ga=T,f=24,s={width},v={height},i=31,m=");
        prop_assert!(encoded.starts_with(&expected_prefix));
        prop_assert!(encoded.ends_with("\x1b\\"));

        // Zero dimension and mis-sized buffer rejections
        prop_assert!(encode_kitty_graphics(&rgb, 0, height).is_none());
        prop_assert!(encode_kitty_graphics(&rgb, width, 0).is_none());
        prop_assert!(encode_kitty_graphics(&rgb[..len - 1], width, height).is_none());
        prop_assert!(encode_kitty_graphics(&[], MAX_GRAPHICS_PIXELS + 1, 1).is_none());
    }

    #[test]
    fn encode_sixel_framing_bounds_and_palette_limit(
        width in 1usize..=6,
        height in 1usize..=6,
        r in any::<u8>(),
        g in any::<u8>(),
        b in any::<u8>(),
    ) {
        let pixels = width.saturating_mul(height);
        let mut rgb = Vec::with_capacity(pixels.saturating_mul(3));
        for _ in 0..pixels {
            rgb.push(r);
            rgb.push(g);
            rgb.push(b);
        }
        let Some(encoded) = encode_sixel(&rgb, width, height) else {
            return Err(TestCaseError::fail("valid single-color RGB image rejected by encode_sixel"));
        };
        let expected_prefix = format!("\x1bPq\"1;1;{width};{height}");
        prop_assert!(encoded.starts_with(&expected_prefix));
        prop_assert!(encoded.ends_with("\x1b\\"));

        // Mis-sized and zero-dimension rejections
        prop_assert!(encode_sixel(&rgb, 0, height).is_none());
        prop_assert!(encode_sixel(&rgb, width, 0).is_none());
        prop_assert!(encode_sixel(&rgb[..rgb.len() - 1], width, height).is_none());

        // Over-palette rejection: MAX_SIXEL_COLORS + 1 distinct colors
        let over_count = MAX_SIXEL_COLORS.saturating_add(1);
        let mut over_rgb = Vec::with_capacity(over_count.saturating_mul(3));
        for idx in 0..over_count {
            let lo = u8::try_from(idx & 0xff).unwrap_or(0);
            let hi = u8::try_from((idx >> 8) & 0xff).unwrap_or(0);
            over_rgb.push(lo);
            over_rgb.push(hi);
            over_rgb.push(0);
        }
        prop_assert!(encode_sixel(&over_rgb, over_count, 1).is_none());
    }
}
