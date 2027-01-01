//! Property-based invariant tests for [`id_worlds::world_terminal`].
//!
//! Covers [`TerminalProfile::tier`], [`DisplayMode`] parsing/round-trip/tier
//! precedence, [`PresenterCounters::record`] monotonicity and saturation,
//! [`TextDelta::between`]/[`TextDelta::apply`] parity, and bounds checks on
//! [`encode_kitty_graphics`] and [`encode_sixel`].

use id_worlds::world_terminal::{
    DisplayMode, MAX_GRAPHICS_PIXELS, PresentationTier, PresenterCounters, TerminalProfile,
    TextDelta, encode_kitty_graphics, encode_sixel,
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
            |(cpr, indexed_color, kitty_graphics, sixel_graphics, sync_out, kitty_kb)| {
                TerminalProfile {
                    cursor_position_report: cpr,
                    indexed_color,
                    kitty_graphics,
                    sixel_graphics,
                    synchronized_output: sync_out,
                    kitty_keyboard: kitty_kb,
                    ..TerminalProfile::default()
                }
            },
        )
}

fn arb_display_mode() -> impl Strategy<Value = DisplayMode> {
    prop_oneof![
        Just(DisplayMode::Auto),
        Just(DisplayMode::Alternate),
        Just(DisplayMode::Primary),
        Just(DisplayMode::Text),
    ]
}

fn arb_lines() -> impl Strategy<Value = Vec<String>> {
    prop::collection::vec("[a-zA-Z0-9 _-]{0,24}", 0..16)
}

proptest! {
    #[test]
    fn terminal_profile_tier_matches_positive_feature_rules(profile in arb_profile()) {
        let tier = profile.tier();
        let has_tier1 = (profile.kitty_graphics || profile.sixel_graphics)
            && profile.synchronized_output;
        let has_tier2 = profile.cursor_position_report && profile.indexed_color;
        if has_tier1 {
            prop_assert_eq!(tier, PresentationTier::Tier1);
        } else if has_tier2 {
            prop_assert_eq!(tier, PresentationTier::Tier2);
        } else {
            prop_assert_eq!(tier, PresentationTier::Tier3);
        }
    }

    #[test]
    fn kitty_keyboard_is_orthogonal_to_visual_tier(mut profile in arb_profile()) {
        profile.kitty_keyboard = false;
        let without_kb = profile.tier();
        profile.kitty_keyboard = true;
        let with_kb = profile.tier();
        prop_assert_eq!(without_kb, with_kb);
    }

    #[test]
    fn display_mode_name_round_trips_parse(mode in arb_display_mode()) {
        prop_assert_eq!(DisplayMode::parse(mode.name()), Some(mode));
    }

    #[test]
    fn display_mode_rejects_unknown_strings(s in "[^a-z]{1,12}|x[a-z]{0,10}") {
        if !matches!(s.as_str(), "auto" | "alternate" | "primary" | "text") {
            prop_assert_eq!(DisplayMode::parse(&s), None);
        }
    }

    #[test]
    fn display_mode_alt_screen_flag_matches_variant(mode in arb_display_mode()) {
        let expected = matches!(mode, DisplayMode::Auto | DisplayMode::Alternate);
        prop_assert_eq!(mode.uses_alt_screen(), expected);
    }

    #[test]
    fn presenter_counters_record_is_monotonic_and_saturating(
        writes in prop::collection::vec((any::<usize>(), any::<bool>()), 0..24),
    ) {
        let mut counters = PresenterCounters::default();
        for (bytes, full) in writes {
            let prev_frames = counters.frames;
            let prev_full = counters.full_render_frames;
            let prev_bytes = counters.presenter_bytes;
            counters.record(bytes, full);
            prop_assert!(counters.frames >= prev_frames);
            prop_assert!(counters.full_render_frames >= prev_full);
            prop_assert!(counters.presenter_bytes >= prev_bytes);
            let delta_full = u64::from(full);
            prop_assert_eq!(counters.full_render_frames, prev_full.saturating_add(delta_full));
        }
    }

    #[test]
    fn text_delta_between_apply_round_trips(prev in arb_lines(), next in arb_lines()) {
        let delta = TextDelta::between(&prev, &next);
        prop_assert_eq!(delta.line_count, next.len());
        prop_assert_eq!(delta.full, prev.is_empty());
        prop_assert_eq!(delta.apply(&prev), next);
        let rendered = delta.render();
        if delta.is_empty() {
            prop_assert!(rendered.is_empty());
        } else {
            prop_assert!(rendered.ends_with("\r\n"));
        }
    }

    #[test]
    fn encode_kitty_graphics_rejects_empty_and_mismatched_buffers(
        width in 0_usize..=8,
        height in 0_usize..=8,
        extra in 1_usize..=4,
    ) {
        let expected_len = width.saturating_mul(height).saturating_mul(3);
        let bad = vec![0_u8; expected_len.saturating_add(extra)];
        prop_assert_eq!(encode_kitty_graphics(&bad, width, height), None);
        if width == 0 || height == 0 {
            prop_assert_eq!(encode_kitty_graphics(&[], width, height), None);
        }
    }

    #[test]
    fn encode_kitty_graphics_accepts_valid_small_rgb_images(
        width in 1_usize..=4,
        height in 1_usize..=4,
        fill in any::<u8>(),
    ) {
        let len = width.saturating_mul(height).saturating_mul(3);
        let rgb = vec![fill; len];
        let encoded = encode_kitty_graphics(&rgb, width, height);
        prop_assert!(encoded.is_some());
        if let Some(frame) = encoded {
            prop_assert!(frame.starts_with("\x1b_Ga=T,f=24,"));
            prop_assert!(frame.ends_with("\x1b\\"));
        }
    }

    #[test]
    fn encode_sixel_accepts_single_color_small_rgb_images(
        width in 1_usize..=4,
        height in 1_usize..=6,
        r in any::<u8>(),
        g in any::<u8>(),
        b in any::<u8>(),
    ) {
        let pixels = width.saturating_mul(height);
        prop_assume!(pixels <= MAX_GRAPHICS_PIXELS);
        let mut rgb = Vec::with_capacity(pixels.saturating_mul(3));
        for _ in 0..pixels {
            rgb.push(r);
            rgb.push(g);
            rgb.push(b);
        }
        let encoded = encode_sixel(&rgb, width, height);
        prop_assert!(encoded.is_some());
        if let Some(frame) = encoded {
            prop_assert!(frame.starts_with("\x1bPq"));
        }
    }
}
