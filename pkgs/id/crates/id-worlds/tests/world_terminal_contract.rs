#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world_terminal::{
    DisplayMode, PresentationTier, TerminalProfile, TextDelta, TierPresenter,
};

#[test]
fn terminal_profile_tiers_and_display_mode_parsing() {
    let bare = TerminalProfile::default();
    assert_eq!(bare.tier(), PresentationTier::Tier3);

    let tier2 = TerminalProfile {
        cursor_position_report: true,
        indexed_color: true,
        ..TerminalProfile::default()
    };
    assert_eq!(tier2.tier(), PresentationTier::Tier2);

    let tier1 = TerminalProfile {
        kitty_graphics: true,
        synchronized_output: true,
        ..tier2
    };
    assert_eq!(tier1.tier(), PresentationTier::Tier1);

    assert_eq!(DisplayMode::parse("auto"), Some(DisplayMode::Auto));
    assert_eq!(
        DisplayMode::parse("alternate"),
        Some(DisplayMode::Alternate)
    );
    assert_eq!(DisplayMode::parse("primary"), Some(DisplayMode::Primary));
    assert_eq!(DisplayMode::parse("text"), Some(DisplayMode::Text));
    assert_eq!(DisplayMode::parse("unknown"), None);
    assert!(DisplayMode::Alternate.uses_alt_screen());
    assert!(!DisplayMode::Text.uses_alt_screen());
}

#[test]
fn text_delta_round_trips_and_tier_presenter_records_frames() {
    let prev = vec!["line 1".to_owned(), "line 2".to_owned()];
    let next = vec![
        "line 1".to_owned(),
        "line 2 edited".to_owned(),
        "line 3".to_owned(),
    ];

    let delta = TextDelta::between(&prev, &next);
    assert!(!delta.is_empty());
    assert!(!delta.full);
    assert_eq!(delta.apply(&prev), next);

    let mut presenter = TierPresenter::for_mode(TerminalProfile::default(), DisplayMode::Text);
    assert_eq!(presenter.tier(), PresentationTier::Tier3);
    assert_eq!(presenter.mode(), DisplayMode::Text);
    let rendered = presenter.render_lines(&next);
    assert!(!rendered.is_empty());
    assert_eq!(presenter.counters().frames, 1);
}
