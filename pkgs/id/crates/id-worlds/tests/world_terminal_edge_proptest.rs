//! Property-based edge-case tests for [`id_worlds::world_terminal`].
//!
//! Exercises terminal profile tier classification, display mode parsing and
//! tier projection, `TextDelta` round-trip invariants, `PresenterCounters`
//! saturation, `TierPresenter` synchronized-output lifecycle, and Kitty/Sixel
//! graphics encoder boundary validation.

use id_worlds::world_terminal::{
    DisplayMode, MAX_GRAPHICS_PIXELS, MAX_SIXEL_COLORS, PresentationTier, PresenterCounters,
    ProbeOutcome, TerminalProfile, TextDelta, TierPresenter,
    encode_kitty_graphics, encode_sixel,
};
use proptest::prelude::*;

fn arb_terminal_profile() -> impl Strategy<Value = TerminalProfile> {
    (
        (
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
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
            proptest::option::of((1_u16..=64, 1_u16..=64)),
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
                ),
                (
                    kitty_rgba,
                    kitty_rgba_zlib,
                    kitty_unicode_placeholders,
                    mouse_sgr,
                    mouse_any_event,
                    mouse_pixels,
                    cell_pixels,
                ),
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

fn arb_display_mode() -> impl Strategy<Value = DisplayMode> {
    prop_oneof![
        Just(DisplayMode::Auto),
        Just(DisplayMode::Alternate),
        Just(DisplayMode::Primary),
        Just(DisplayMode::Text),
    ]
}

fn arb_lines() -> impl Strategy<Value = Vec<String>> {
    proptest::collection::vec("[a-zA-Z0-9 _.:;/-]{0,40}", 0..20)
}

proptest! {
    #[test]
    fn terminal_profile_tier_classification_and_orthogonality(
        profile in arb_terminal_profile(),
        flip_kb in any::<bool>(),
        flip_png in any::<bool>(),
        flip_rgba in any::<bool>(),
        flip_zlib in any::<bool>(),
        flip_up in any::<bool>(),
        flip_sgr in any::<bool>(),
        flip_any in any::<bool>(),
        flip_px in any::<bool>(),
        alt_cell in proptest::option::of((1_u16..=64, 1_u16..=64)),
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

        let mut orthogonal = profile;
        orthogonal.kitty_keyboard ^= flip_kb;
        orthogonal.kitty_png ^= flip_png;
        orthogonal.kitty_rgba ^= flip_rgba;
        orthogonal.kitty_rgba_zlib ^= flip_zlib;
        orthogonal.kitty_unicode_placeholders ^= flip_up;
        orthogonal.mouse_sgr ^= flip_sgr;
        orthogonal.mouse_any_event ^= flip_any;
        orthogonal.mouse_pixels ^= flip_px;
        orthogonal.cell_pixels = alt_cell;
        prop_assert_eq!(orthogonal.tier(), expected);
    }

    #[test]
    fn display_mode_parse_roundtrip_and_tier_matrix(
        profile in arb_terminal_profile(),
        mode in arb_display_mode(),
        noise in "[A-Za-z0-9 _-]{0,16}",
    ) {
        prop_assert_eq!(DisplayMode::parse(mode.name()), Some(mode));
        if !matches!(noise.as_str(), "auto" | "alternate" | "primary" | "text") {
            prop_assert_eq!(DisplayMode::parse(&noise), None);
        }

        let expected_alt = matches!(mode, DisplayMode::Auto | DisplayMode::Alternate);
        prop_assert_eq!(mode.uses_alt_screen(), expected_alt);

        let mut outcome = ProbeOutcome::default();
        outcome.profile = profile;
        let expected_tier = match mode {
            DisplayMode::Auto => profile.tier(),
            DisplayMode::Alternate | DisplayMode::Primary => match profile.tier() {
                PresentationTier::Tier1 => PresentationTier::Tier1,
                PresentationTier::Tier2 | PresentationTier::Tier3 => PresentationTier::Tier2,
            },
            DisplayMode::Text => PresentationTier::Tier3,
        };
        prop_assert_eq!(mode.tier(&outcome), expected_tier);

        let presenter = TierPresenter::for_mode(profile, mode);
        prop_assert_eq!(presenter.tier(), expected_tier);
        prop_assert_eq!(presenter.mode(), mode);
        prop_assert_eq!(presenter.profile(), profile);
    }

    #[test]
    fn text_delta_between_apply_roundtrip_and_invariants(
        prev in arb_lines(),
        next in arb_lines(),
    ) {
        let delta = TextDelta::between(&prev, &next);
        prop_assert_eq!(delta.line_count, next.len());
        prop_assert_eq!(delta.apply(&prev), next.clone());

        if prev == next {
            prop_assert!(delta.is_empty());
            prop_assert!(delta.changed.is_empty());
            // Production: `full` means the previous view was empty
            // (world_terminal.rs TextDelta::between), not a length change.
            prop_assert_eq!(delta.full, prev.is_empty());
            prop_assert!(delta.render().is_empty());
        } else if prev.len() != next.len() {
            prop_assert_eq!(delta.full, prev.is_empty());
            let expected_changed: Vec<(usize, String)> = next
                .iter()
                .enumerate()
                .filter(|(idx, line)| prev.get(*idx) != Some(line))
                .map(|(idx, line)| (idx, line.clone()))
                .collect();
            prop_assert_eq!(delta.changed, expected_changed);
        } else {
            prop_assert!(!delta.full);
            prop_assert!(!delta.is_empty());
            for (idx, line) in &delta.changed {
                prop_assert!(idx < &next.len());
                prop_assert_ne!(&prev[*idx], line);
                prop_assert_eq!(&next[*idx], line);
            }
            for pair in delta.changed.windows(2) {
                prop_assert!(pair[0].0 < pair[1].0);
            }
        }
    }

    #[test]
    fn presenter_counters_accumulate_and_saturate(
        events in proptest::collection::vec((0_usize..=10_000, any::<bool>()), 0..32),
    ) {
        let mut counters = PresenterCounters::default();
        let mut expected_frames = 0_u64;
        let mut expected_full = 0_u64;
        let mut expected_bytes = 0_u64;
        for (bytes, full) in events {
            counters.record(bytes, full);
            expected_frames = expected_frames.saturating_add(1);
            if full {
                expected_full = expected_full.saturating_add(1);
            }
            let added = u64::try_from(bytes).unwrap_or(u64::MAX);
            expected_bytes = expected_bytes.saturating_add(added);
        }
        prop_assert_eq!(counters.frames, expected_frames);
        prop_assert_eq!(counters.full_render_frames, expected_full);
        prop_assert_eq!(counters.presenter_bytes, expected_bytes);

        let mut maxed = PresenterCounters {
            frames: u64::MAX,
            full_render_frames: u64::MAX,
            presenter_bytes: u64::MAX,
        };
        maxed.record(512, true);
        prop_assert_eq!(maxed.frames, u64::MAX);
        prop_assert_eq!(maxed.full_render_frames, u64::MAX);
        prop_assert_eq!(maxed.presenter_bytes, u64::MAX);
    }

    #[test]
    fn tier_presenter_render_lines_and_finish_lifecycle(
        profile in arb_terminal_profile(),
        mode in arb_display_mode(),
        frame1 in proptest::collection::vec("[a-z0-9]{1,16}", 1..8),
        frame2 in proptest::collection::vec("[a-z0-9]{1,16}", 1..8),
    ) {
        let mut presenter = TierPresenter::for_mode(profile, mode);
        let out1 = presenter.render_lines(&frame1);
        prop_assert_eq!(presenter.counters().frames, 1);
        prop_assert_eq!(presenter.counters().full_render_frames, 1);

        // Production: render_lines is the Tier 3 text-delta path
        // (world_terminal.rs TierPresenter::render_lines) and never
        // brackets synchronized output; sync bracketing belongs to the
        // screen/image paths. The first frame renders every line CRLF-
        // terminated because the previous text starts empty.
        let expected_out1: String = frame1.iter().map(|line| format!("{line}\r\n")).collect();
        prop_assert_eq!(out1, expected_out1);

        presenter.invalidate();
        let _out2 = presenter.render_lines(&frame2);
        prop_assert_eq!(presenter.counters().frames, 2);
        prop_assert_eq!(presenter.counters().full_render_frames, 2);

        // render_lines never sets sync_used, so finish restores nothing.
        prop_assert!(presenter.finish().is_empty());
        prop_assert!(presenter.finish().is_empty());
    }

    #[test]
    fn encode_kitty_graphics_valid_and_boundary_cases(
        width in 1_usize..=24,
        height in 1_usize..=24,
        fill in any::<u8>(),
    ) {
        let rgb = vec![fill; width * height * 3];
        let encoded = encode_kitty_graphics(&rgb, width, height);
        prop_assert!(encoded.is_some());
        if let Some(payload) = encoded {
            let prefix = format!("\x1b_Ga=T,f=24,s={width},v={height},i=31,m=");
            prop_assert!(payload.starts_with(&prefix));
            prop_assert!(payload.ends_with("\x1b\\"));
            prop_assert!(payload.contains("m=0;"));
        }

        // Zero dimensions, mis-sized buffers, overflow, and over-cap are rejected.
        prop_assert_eq!(encode_kitty_graphics(&[], 0, height), None);
        prop_assert_eq!(encode_kitty_graphics(&[], width, 0), None);
        let short = vec![fill; width * height * 3 - 1];
        prop_assert_eq!(encode_kitty_graphics(&short, width, height), None);
        prop_assert_eq!(encode_kitty_graphics(&rgb, usize::MAX, 2), None);
        prop_assert_eq!(
            encode_kitty_graphics(&[], MAX_GRAPHICS_PIXELS + 1, 1),
            None
        );
    }

    #[test]
    fn encode_sixel_valid_and_palette_cap(
        width in 1_usize..=12,
        height in 1_usize..=14,
        color_a in (any::<u8>(), any::<u8>(), any::<u8>()),
        color_b in (any::<u8>(), any::<u8>(), any::<u8>()),
    ) {
        let pixels = width * height;
        let mut rgb = Vec::with_capacity(pixels * 3);
        for idx in 0..pixels {
            let (r, g, b) = if idx % 2 == 0 { color_a } else { color_b };
            rgb.push(r);
            rgb.push(g);
            rgb.push(b);
        }
        let encoded = encode_sixel(&rgb, width, height);
        prop_assert!(encoded.is_some());
        if let Some(sixel) = encoded {
            let header = format!("\x1bPq\"1;1;{width};{height}");
            prop_assert!(sixel.starts_with(&header));
            prop_assert!(sixel.ends_with("\x1b\\"));
        }

        // Zero, mis-sized, and overflow inputs return None.
        prop_assert_eq!(encode_sixel(&[], 0, height), None);
        prop_assert_eq!(encode_sixel(&[], width, 0), None);
        prop_assert_eq!(encode_sixel(&rgb[..rgb.len() - 1], width, height), None);
        prop_assert_eq!(encode_sixel(&rgb, usize::MAX, 2), None);
    }
}

#[test]
fn encode_sixel_rejects_more_than_max_sixel_colors() {
    let count = MAX_SIXEL_COLORS + 1;
    let mut rgb = Vec::with_capacity(count * 3);
    for idx in 0..count {
        let r = u8::try_from(idx & 0xff).unwrap_or(0);
        let g = u8::try_from((idx >> 8) & 0xff).unwrap_or(0);
        rgb.push(r);
        rgb.push(g);
        rgb.push(0);
    }
    assert_eq!(encode_sixel(&rgb, count, 1), None);
}
