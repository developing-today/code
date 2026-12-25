#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world_terminal::{
    DisplayMode, MAX_GRAPHICS_PIXELS, MAX_SIXEL_COLORS, PresentationTier, SYNC_OUTPUT_BEGIN,
    SYNC_OUTPUT_END, TerminalProfile, TextDelta, TierPresenter,
};

#[test]
fn terminal_constants_and_display_mode_parsing() {
    assert_eq!(DisplayMode::ENV_NAME, "ID_DISPLAY");
    assert_eq!(MAX_GRAPHICS_PIXELS, 65_536);
    assert_eq!(MAX_SIXEL_COLORS, 256);
    assert!(SYNC_OUTPUT_BEGIN.starts_with('\x1b'));
    assert!(SYNC_OUTPUT_END.starts_with('\x1b'));

    let auto = DisplayMode::parse("auto").unwrap();
    assert_eq!(auto.name(), "auto");
    assert!(DisplayMode::parse("not-a-mode").is_none());
}

#[test]
fn terminal_profile_tier_and_presenter_state() {
    let minimal = TerminalProfile::default();
    let tier = minimal.tier();
    assert!(matches!(
        tier,
        PresentationTier::Tier1 | PresentationTier::Tier2 | PresentationTier::Tier3
    ));

    let presenter = TierPresenter::new(minimal);
    assert_eq!(presenter.tier(), tier);
    assert_eq!(presenter.counters().frames, 0);
}

#[test]
fn text_delta_between_and_apply_reconstruct_target_lines() {
    let prev = vec!["line 1".to_owned(), "line 2".to_owned()];
    let same_delta = TextDelta::between(&prev, &prev);
    assert!(same_delta.is_empty());

    let next = vec![
        "line 1".to_owned(),
        "line 2 edited".to_owned(),
        "line 3".to_owned(),
    ];
    let delta = TextDelta::between(&prev, &next);
    assert!(!delta.is_empty());
    assert_eq!(delta.apply(&prev), next);
    assert!(!delta.render().is_empty());
}
