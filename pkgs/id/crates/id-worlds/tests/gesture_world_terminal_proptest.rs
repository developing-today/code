//! Property-based tests for [`id_worlds::world_session::AndroidGestures`] and
//! [`id_worlds::world_terminal`] presentation tiers, `TextDelta`, `PresenterCounters`,
//! and Kitty/Sixel image encoders.
//!
//! Wave 63 audit batch (`Refs #20785`).

use id_worlds::world_session::{AndroidGestureOutput, AndroidGestures, TouchInput};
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
            |(cpr, color, kitty, sixel, sync, kb)| TerminalProfile {
                cursor_position_report: cpr,
                indexed_color: color,
                kitty_graphics: kitty,
                sixel_graphics: sixel,
                synchronized_output: sync,
                kitty_keyboard: kb,
                ..TerminalProfile::default()
            },
        )
}

proptest! {
    /// Stationary tap classification: `is_click` is true iff the contact never moved,
    /// released at the same cell, and `held_duration_ms < 250`.
    #[test]
    fn android_gesture_tap_and_long_press_invariants(
        pointer_id in 0_u32..=100,
        x in 0_u16..=400,
        y in 0_u16..=200,
        down_ms in 0_u64..=1_000_000,
        hold_ms in 0_u64..=2_000,
    ) {
        let mut g = AndroidGestures::new();

        // Press emits exactly one Android pointer press frame.
        let down_out = g.handle(TouchInput::Down {
            pointer_id,
            x,
            y,
            at_ms: down_ms,
        });
        prop_assert_eq!(down_out.len(), 1);
        match &down_out[0] {
            AndroidGestureOutput::Frame(val) => {
                prop_assert_eq!(val["type"].as_str(), Some("pointer"));
                prop_assert_eq!(val["event"].as_str(), Some("press"));
                prop_assert_eq!(val["environment"].as_str(), Some("android"));
                prop_assert_eq!(val["pointer_id"].as_u64(), Some(u64::from(pointer_id)));
            }
            AndroidGestureOutput::Refused { .. } => {
                prop_assert!(false, "primary press must not be refused");
            }
        }

        // Second simultaneous contact is always refused with multi_touch_deferred.
        let second = g.handle(TouchInput::Down {
            pointer_id: pointer_id.wrapping_add(1),
            x,
            y,
            at_ms: down_ms,
        });
        prop_assert_eq!(
            second,
            vec![AndroidGestureOutput::Refused {
                gesture: "press",
                reason: "multi_touch_deferred".to_owned(),
            }]
        );

        // Advancing time synthesizes long_press at most once when hold_ms >= 500.
        let check_at = down_ms.saturating_add(hold_ms);
        let lp1 = g.advance_time(check_at);
        if hold_ms >= 500 {
            prop_assert_eq!(lp1.len(), 1);
            if let AndroidGestureOutput::Frame(val) = &lp1[0] {
                prop_assert_eq!(val["event"].as_str(), Some("long_press"));
            } else {
                prop_assert!(false, "expected long_press frame");
            }
            // Second advance_time never duplicates long_press.
            prop_assert!(g.advance_time(check_at.saturating_add(1_000)).is_empty());
        } else {
            prop_assert!(lp1.is_empty());
        }

        // Release carries exact held_duration_ms and is_click classification.
        let up_out = g.handle(TouchInput::Up {
            pointer_id,
            x,
            y,
            at_ms: check_at,
        });
        prop_assert_eq!(up_out.len(), 1);
        match &up_out[0] {
            AndroidGestureOutput::Frame(val) => {
                prop_assert_eq!(val["event"].as_str(), Some("release"));
                prop_assert_eq!(val["held_duration_ms"].as_u64(), Some(hold_ms));
                prop_assert_eq!(val["is_click"].as_bool(), Some(hold_ms < 250));
            }
            AndroidGestureOutput::Refused { .. } => {
                prop_assert!(false, "release must not be refused");
            }
        }

        // Disconnect after release emits nothing.
        prop_assert!(g.disconnect().is_empty());
    }

    /// Out-of-subset Android gestures (pinch, stylus hover, secondary press) are refused
    /// with exact wire reasons, and disconnect cancels any open press at its last cell.
    #[test]
    fn android_gesture_refusals_and_disconnect_cancel(
        pointer_id in 0_u32..=50,
        x0 in 0_u16..=200,
        y0 in 0_u16..=200,
        x1 in 0_u16..=200,
        y1 in 0_u16..=200,
        dx in -50_i64..=50,
        dy in -50_i64..=50,
    ) {
        let mut g = AndroidGestures::new();

        prop_assert_eq!(
            g.handle(TouchInput::PinchStart),
            vec![AndroidGestureOutput::Refused {
                gesture: "pinch",
                reason: "gesture_not_in_subset".to_owned(),
            }]
        );
        prop_assert_eq!(
            g.handle(TouchInput::StylusHover { x: x0, y: y0 }),
            vec![AndroidGestureOutput::Refused {
                gesture: "hover",
                reason: "hover_unsupported".to_owned(),
            }]
        );
        prop_assert_eq!(
            g.handle(TouchInput::SecondaryDown { x: x0, y: y0 }),
            vec![AndroidGestureOutput::Refused {
                gesture: "secondary_press",
                reason: "no_secondary_button".to_owned(),
            }]
        );

        let pan = g.handle(TouchInput::Pan { x: x0, y: y0, dx, dy });
        prop_assert_eq!(pan.len(), 1);
        if let AndroidGestureOutput::Frame(val) = &pan[0] {
            prop_assert_eq!(val["event"].as_str(), Some("scroll"));
            prop_assert_eq!(val["dx"].as_i64(), Some(dx));
            prop_assert_eq!(val["dy"].as_i64(), Some(dy));
        } else {
            prop_assert!(false, "pan must emit scroll frame");
        }

        let _ = g.handle(TouchInput::Down {
            pointer_id,
            x: x0,
            y: y0,
            at_ms: 100,
        });
        let mv = g.handle(TouchInput::Move {
            pointer_id,
            x: x1,
            y: y1,
        });
        if x1 == x0 && y1 == y0 {
            prop_assert!(mv.is_empty());
        } else {
            prop_assert_eq!(mv.len(), 1);
            // Moving suppresses long_press synthesis.
            prop_assert!(g.advance_time(10_000).is_empty());
        }

        // Disconnect cancels the open press at (x1, y1) and clears state.
        let disc = g.disconnect();
        prop_assert_eq!(disc.len(), 1);
        if let AndroidGestureOutput::Frame(val) = &disc[0] {
            prop_assert_eq!(val["event"].as_str(), Some("cancel"));
            prop_assert_eq!(val["x"].as_u64(), Some(u64::from(x1)));
            prop_assert_eq!(val["y"].as_u64(), Some(u64::from(y1)));
        } else {
            prop_assert!(false, "disconnect must emit cancel frame");
        }
        prop_assert!(g.disconnect().is_empty());
    }

    /// `TerminalProfile::tier` and `DisplayMode` enforce tier-selection rules and
    /// `name`/`parse` round-trips.
    #[test]
    fn terminal_profile_and_display_mode_invariants(
        profile in arb_profile(),
    ) {
        // `ProbeOutcome::conflicted` is pub(crate) by design, so the
        // struct-update literal cannot be used from an integration test;
        // build the same value (profile set, replay empty, conflicted
        // default false) by mutating the public fields of a default.
        let mut outcome = ProbeOutcome::default();
        outcome.profile = profile;
        outcome.replay = Vec::new();
        let expected_tier = if (profile.kitty_graphics || profile.sixel_graphics)
            && profile.synchronized_output
        {
            PresentationTier::Tier1
        } else if profile.cursor_position_report && profile.indexed_color {
            PresentationTier::Tier2
        } else {
            PresentationTier::Tier3
        };
        prop_assert_eq!(profile.tier(), expected_tier);
        prop_assert_eq!(outcome.tier(), expected_tier);

        // DisplayMode::Auto preserves probe tier; Text always forces Tier3;
        // Alternate and Primary keep Tier1 if probed else elevate to Tier2.
        prop_assert_eq!(DisplayMode::Auto.tier(&outcome), expected_tier);
        prop_assert_eq!(DisplayMode::Text.tier(&outcome), PresentationTier::Tier3);
        let cursor_expected = match expected_tier {
            PresentationTier::Tier1 => PresentationTier::Tier1,
            PresentationTier::Tier2 | PresentationTier::Tier3 => PresentationTier::Tier2,
        };
        prop_assert_eq!(DisplayMode::Alternate.tier(&outcome), cursor_expected);
        prop_assert_eq!(DisplayMode::Primary.tier(&outcome), cursor_expected);

        for mode in [
            DisplayMode::Auto,
            DisplayMode::Alternate,
            DisplayMode::Primary,
            DisplayMode::Text,
        ] {
            prop_assert_eq!(DisplayMode::parse(mode.name()), Some(mode));
        }
        prop_assert_eq!(DisplayMode::parse("invalid-mode"), None);
        prop_assert!(DisplayMode::Auto.uses_alt_screen());
        prop_assert!(DisplayMode::Alternate.uses_alt_screen());
        prop_assert!(!DisplayMode::Primary.uses_alt_screen());
        prop_assert!(!DisplayMode::Text.uses_alt_screen());
    }

    /// `TextDelta::between` + `TextDelta::apply` is an exact state-transition oracle:
    /// `TextDelta::between(&prev, &next).apply(&prev) == next`.
    #[test]
    fn text_delta_between_and_apply_exact_roundtrip(
        prev in prop::collection::vec("[a-zA-Z0-9 ]{0,20}", 0..12),
        next in prop::collection::vec("[a-zA-Z0-9 ]{0,20}", 0..12),
    ) {
        let delta = TextDelta::between(&prev, &next);
        prop_assert_eq!(delta.apply(&prev), next.clone());
        prop_assert_eq!(delta.line_count, next.len());
        prop_assert_eq!(delta.full, prev.is_empty());
        prop_assert_eq!(delta.is_empty(), delta.changed.is_empty());

        let rendered = delta.render();
        let expected_crlf_count = delta.changed.len();
        prop_assert_eq!(rendered.matches("\r\n").count(), expected_crlf_count);
    }

    /// `PresenterCounters::record` tracks frame counts, full-render counts, and byte totals
    /// monotonically without overflowing.
    #[test]
    fn presenter_counters_monotonic_accounting(
        writes in prop::collection::vec((0_usize..=10_000, any::<bool>()), 0..32),
    ) {
        let mut counters = PresenterCounters::default();
        let mut expected_bytes = 0_u64;
        let mut expected_full = 0_u64;
        for (bytes, is_full) in &writes {
            counters.record(*bytes, *is_full);
            expected_bytes = expected_bytes.saturating_add(u64::try_from(*bytes).unwrap_or(u64::MAX));
            if *is_full {
                expected_full = expected_full.saturating_add(1);
            }
        }
        prop_assert_eq!(counters.frames, u64::try_from(writes.len()).unwrap_or(u64::MAX));
        prop_assert_eq!(counters.full_render_frames, expected_full);
        prop_assert_eq!(counters.presenter_bytes, expected_bytes);
        prop_assert!(counters.full_render_frames <= counters.frames);
    }

    /// `encode_kitty_graphics` and `encode_sixel` accept valid bounded RGB images with
    /// well-formed APC/DCS framing and reject zero/mis-sized/oversized inputs.
    #[test]
    fn kitty_and_sixel_encoders_framing_and_rejection(
        width in 1_usize..=8,
        height in 1_usize..=8,
        r in any::<u8>(),
        g in any::<u8>(),
        b in any::<u8>(),
    ) {
        let pixels = width * height;
        let mut rgb = Vec::with_capacity(pixels * 3);
        for _ in 0..pixels {
            rgb.push(r);
            rgb.push(g);
            rgb.push(b);
        }

        // Valid Kitty graphics encoding starts with APC and ends with ST.
        let kitty = encode_kitty_graphics(&rgb, width, height);
        prop_assert!(kitty.is_some());
        if let Some(encoded) = kitty {
            prop_assert!(encoded.starts_with("\x1b_Ga=T,f=24,"));
            prop_assert!(encoded.ends_with("\x1b\\"));
        }

        // Valid single-color Sixel encoding starts with DCS and ends with ST.
        let sixel = encode_sixel(&rgb, width, height);
        prop_assert!(sixel.is_some());
        if let Some(encoded) = sixel {
            prop_assert!(encoded.starts_with("\x1bPq"));
            prop_assert!(encoded.ends_with("\x1b\\"));
        }

        // Mis-sized buffer, zero dimensions, and oversized dimensions are rejected.
        prop_assert!(encode_kitty_graphics(&rgb[..rgb.len() - 1], width, height).is_none());
        prop_assert!(encode_sixel(&rgb[..rgb.len() - 1], width, height).is_none());
        prop_assert!(encode_kitty_graphics(&[], 0, height).is_none());
        prop_assert!(encode_sixel(&[], width, 0).is_none());
        prop_assert!(encode_kitty_graphics(&rgb, MAX_GRAPHICS_PIXELS + 1, 1).is_none());
        prop_assert!(encode_sixel(&rgb, MAX_GRAPHICS_PIXELS + 1, 1).is_none());
    }
}
