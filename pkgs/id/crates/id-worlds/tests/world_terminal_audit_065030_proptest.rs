//! Additive property-based and boundary tests for `id_worlds::world_terminal`.
//!
//! Static audit batch `id-worlds-world-terminal-audit-065030-v1` (Refs #20785).

use id_worlds::world_terminal::{
    DisplayMode, MAX_GRAPHICS_PIXELS, MAX_SIXEL_COLORS, PresentationTier, PresenterCounters,
    ProbeOutcome, SYNC_OUTPUT_BEGIN, SYNC_OUTPUT_END, TerminalProfile, TextDelta, TierPresenter,
    encode_kitty_graphics, encode_sixel,
};
use proptest::prelude::*;

fn mode_from_idx(idx: u8) -> DisplayMode {
    match idx % 4 {
        0 => DisplayMode::Auto,
        1 => DisplayMode::Alternate,
        2 => DisplayMode::Primary,
        _ => DisplayMode::Text,
    }
}

proptest! {
    #[test]
    fn prop_text_delta_between_and_apply_roundtrip_and_render_crlf(
        prev in proptest::collection::vec("[a-zA-Z0-9 _.-]{0,32}", 0..24),
        next in proptest::collection::vec("[a-zA-Z0-9 _.-]{0,32}", 0..24),
    ) {
        let delta = TextDelta::between(&prev, &next);
        prop_assert_eq!(delta.apply(&prev), next.clone());
        prop_assert_eq!(delta.line_count, next.len());
        prop_assert_eq!(delta.full, prev.is_empty());
        prop_assert_eq!(delta.is_empty(), delta.changed.is_empty());

        let mut last_idx: Option<usize> = None;
        let mut expected_render = String::new();
        for (idx, line) in &delta.changed {
            prop_assert!(*idx < next.len());
            if let Some(prev_idx) = last_idx {
                prop_assert!(*idx > prev_idx);
            }
            last_idx = Some(*idx);
            expected_render.push_str(line);
            expected_render.push_str("\r\n");
        }
        prop_assert_eq!(delta.render(), expected_render);
    }

    #[test]
    fn prop_terminal_profile_and_display_mode_tier_invariants(
        cpr in any::<bool>(),
        indexed in any::<bool>(),
        kitty in any::<bool>(),
        sixel in any::<bool>(),
        sync_out in any::<bool>(),
        kitty_kb in any::<bool>(),
        mouse_sgr in any::<bool>(),
        mouse_any in any::<bool>(),
        mouse_px in any::<bool>(),
        mode_idx in 0u8..=3u8,
    ) {
        let profile = TerminalProfile {
            cursor_position_report: cpr,
            indexed_color: indexed,
            kitty_graphics: kitty,
            sixel_graphics: sixel,
            synchronized_output: sync_out,
            kitty_keyboard: kitty_kb,
            mouse_sgr,
            mouse_any_event: mouse_any,
            mouse_pixels: mouse_px,
            ..TerminalProfile::default()
        };

        let expected_tier = if (kitty || sixel) && sync_out {
            PresentationTier::Tier1
        } else if cpr && indexed {
            PresentationTier::Tier2
        } else {
            PresentationTier::Tier3
        };
        prop_assert_eq!(profile.tier(), expected_tier);

        // Orthogonality: keyboard and mouse flags never alter visual presentation tier.
        let mut flipped = profile;
        flipped.kitty_keyboard = !flipped.kitty_keyboard;
        flipped.mouse_sgr = !flipped.mouse_sgr;
        flipped.mouse_any_event = !flipped.mouse_any_event;
        flipped.mouse_pixels = !flipped.mouse_pixels;
        prop_assert_eq!(flipped.tier(), expected_tier);

        // `ProbeOutcome::conflicted` is crate-private, so build the
        // default (non-conflicted) outcome and set the public fields.
        let mut outcome = ProbeOutcome::default();
        outcome.profile = profile;
        outcome.replay = Vec::new();
        let mode = mode_from_idx(mode_idx);
        let presenter = TierPresenter::from_outcome_for_mode(&outcome, mode);
        prop_assert_eq!(presenter.mode(), mode);
        prop_assert_eq!(presenter.profile(), profile);
        prop_assert_eq!(presenter.tier(), mode.tier(&outcome));

        match mode {
            DisplayMode::Auto => prop_assert_eq!(presenter.tier(), expected_tier),
            DisplayMode::Alternate | DisplayMode::Primary => {
                if expected_tier == PresentationTier::Tier1 {
                    prop_assert_eq!(presenter.tier(), PresentationTier::Tier1);
                } else {
                    prop_assert_eq!(presenter.tier(), PresentationTier::Tier2);
                }
            }
            DisplayMode::Text => prop_assert_eq!(presenter.tier(), PresentationTier::Tier3),
        }
    }

    #[test]
    fn prop_encode_kitty_graphics_and_sixel_framing_and_bounds(
        width in 1usize..=16,
        height in 1usize..=16,
        palette in proptest::collection::vec((any::<u8>(), any::<u8>(), any::<u8>()), 1..=4),
        seed in any::<u8>(),
    ) {
        let pixels = width.saturating_mul(height);
        let mut rgb = Vec::with_capacity(pixels.saturating_mul(3));
        for i in 0..pixels {
            let slot = (i.wrapping_add(usize::from(seed))) % palette.len();
            if let Some(&(r, g, b)) = palette.get(slot) {
                rgb.push(r);
                rgb.push(g);
                rgb.push(b);
            }
        }

        let kitty = encode_kitty_graphics(&rgb, width, height);
        prop_assert!(kitty.is_some());
        if let Some(encoded) = kitty {
            let prefix = format!("\x1b_Ga=T,f=24,s={width},v={height},i=31,");
            prop_assert!(encoded.starts_with(&prefix));
            prop_assert!(encoded.ends_with("\x1b\\"));
            prop_assert!(encoded.contains("m=0;"));
        }

        let sixel = encode_sixel(&rgb, width, height);
        prop_assert!(sixel.is_some());
        if let Some(encoded) = sixel {
            let prefix = format!("\x1bPq\"1;1;{width};{height}");
            prop_assert!(encoded.starts_with(&prefix));
            prop_assert!(encoded.ends_with("\x1b\\"));
        }

        if let Some(truncated) = rgb.get(..rgb.len().saturating_sub(1)) {
            prop_assert!(encode_kitty_graphics(truncated, width, height).is_none());
            prop_assert!(encode_sixel(truncated, width, height).is_none());
        }
    }

    #[test]
    fn prop_tier_presenter_counters_and_text_delta_convergence(
        frames in proptest::collection::vec(
            proptest::collection::vec("[a-z0-9 ]{0,24}", 0..10),
            1..=8,
        ),
    ) {
        let mut presenter = TierPresenter::for_mode(TerminalProfile::default(), DisplayMode::Text);
        prop_assert_eq!(presenter.tier(), PresentationTier::Tier3);

        // Counters record emitted frames only: a delta with no changed
        // lines (empty, unchanged, or removal-only frame) writes nothing
        // and is not counted, and a full render is counted only when it
        // is emitted. Model that contract from the frame sequence.
        let mut reconstructed: Vec<String> = Vec::new();
        let mut previous: Vec<String> = Vec::new();
        let mut expected_frames = 0u64;
        let mut expected_full_render_frames = 0u64;
        for frame in &frames {
            let emitted = frame
                .iter()
                .enumerate()
                .any(|(idx, line)| previous.get(idx) != Some(line));
            if emitted {
                expected_frames = expected_frames.saturating_add(1);
                if previous.is_empty() {
                    expected_full_render_frames = expected_full_render_frames.saturating_add(1);
                }
            }
            let delta = presenter.render_text_delta(frame);
            reconstructed = delta.apply(&reconstructed);
            prop_assert_eq!(&reconstructed, frame);
            prop_assert_eq!(presenter.counters().frames, expected_frames);
            prop_assert_eq!(
                presenter.counters().full_render_frames,
                expected_full_render_frames
            );
            previous = frame.clone();
        }

        presenter.invalidate();
        if let Some(last) = frames.last() {
            let full_delta = presenter.render_text_delta(last);
            prop_assert!(full_delta.full);
            prop_assert_eq!(&full_delta.apply(&[]), last);
        }
    }
}

#[test]
fn boundary_display_mode_parse_name_alt_screen_and_counters_saturation() {
    assert_eq!(DisplayMode::ENV_NAME, "ID_DISPLAY");
    assert_eq!(DisplayMode::default(), DisplayMode::Auto);

    let all_modes = [
        (DisplayMode::Auto, "auto", true),
        (DisplayMode::Alternate, "alternate", true),
        (DisplayMode::Primary, "primary", false),
        (DisplayMode::Text, "text", false),
    ];
    for (mode, expected_name, expected_alt) in all_modes {
        assert_eq!(mode.name(), expected_name);
        assert_eq!(DisplayMode::parse(expected_name), Some(mode));
        assert_eq!(mode.uses_alt_screen(), expected_alt);
    }

    assert_eq!(DisplayMode::parse(""), None);
    assert_eq!(DisplayMode::parse("AUTO"), None);
    assert_eq!(DisplayMode::parse("unknown"), None);

    let mut counters = PresenterCounters {
        frames: u64::MAX,
        full_render_frames: u64::MAX,
        presenter_bytes: u64::MAX - 4,
    };
    counters.record(100, true);
    assert_eq!(counters.frames, u64::MAX);
    assert_eq!(counters.full_render_frames, u64::MAX);
    assert_eq!(counters.presenter_bytes, u64::MAX);

    let mut presenter = TierPresenter::new(TerminalProfile::default());
    assert!(presenter.finish().is_empty());
    assert_eq!(SYNC_OUTPUT_BEGIN, "\x1b[?2026h");
    assert_eq!(SYNC_OUTPUT_END, "\x1b[?2026l");
}

#[test]
fn boundary_graphics_encoders_reject_empty_oversized_overflow_and_over_palette() {
    assert!(encode_kitty_graphics(&[], 0, 0).is_none());
    assert!(encode_kitty_graphics(&[], 0, 4).is_none());
    assert!(encode_kitty_graphics(&[], 4, 0).is_none());
    assert!(encode_kitty_graphics(&[], usize::MAX, 2).is_none());
    assert!(encode_kitty_graphics(&[], MAX_GRAPHICS_PIXELS.saturating_add(1), 1).is_none());

    assert!(encode_sixel(&[], 0, 0).is_none());
    assert!(encode_sixel(&[], 0, 4).is_none());
    assert!(encode_sixel(&[], 4, 0).is_none());
    assert!(encode_sixel(&[], usize::MAX, 2).is_none());
    assert!(encode_sixel(&[], MAX_GRAPHICS_PIXELS.saturating_add(1), 1).is_none());

    // Exactly MAX_SIXEL_COLORS (256) distinct colors succeeds.
    let mut rgb_256 = Vec::with_capacity(MAX_SIXEL_COLORS.saturating_mul(3));
    for i in 0..MAX_SIXEL_COLORS {
        let low = u8::try_from(i & 0xff).unwrap_or(0);
        rgb_256.push(low);
        rgb_256.push(low.wrapping_mul(3));
        rgb_256.push(low.wrapping_mul(7));
    }
    assert!(encode_sixel(&rgb_256, MAX_SIXEL_COLORS, 1).is_some());

    // MAX_SIXEL_COLORS + 1 (257) distinct colors is rejected with None.
    let mut rgb_257 = rgb_256;
    rgb_257.extend_from_slice(&[0, 1, 2]);
    assert!(encode_sixel(&rgb_257, MAX_SIXEL_COLORS.saturating_add(1), 1).is_none());
}
