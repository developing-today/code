//! Integration tests for `id_bevy_presenter::focus::FocusTour`.
//!
//! Verifies default focus state, deterministic 2x2 grid navigation across all
//! four controls, preview activation and clearing, `Back`/`reset` behavior,
//! and terminal/title-bar `text_fallback` formatting.

use id_bevy_presenter::focus::{FocusInput, FocusTarget, FocusTour};

#[test]
fn focus_tour_default_starts_on_support_without_preview() {
    let tour = FocusTour::default();
    assert_eq!(tour.focused(), FocusTarget::Support);
    assert_eq!(tour.preview(), None);
    assert!(!tour.is_previewing());

    let fallback = tour.text_fallback();
    assert!(fallback.contains("Public projection: Community garden schedule"));
    assert!(fallback.contains("Focus: Support"));
    assert!(!fallback.contains("Preview only:"));
}

#[test]
fn focus_tour_traverses_two_by_two_grid_deterministically() {
    let mut tour = FocusTour::default();

    tour.input(FocusInput::Right);
    assert_eq!(tour.focused(), FocusTarget::Pass);

    tour.input(FocusInput::Down);
    assert_eq!(tour.focused(), FocusTarget::Results);

    tour.input(FocusInput::Left);
    assert_eq!(tour.focused(), FocusTarget::Details);

    tour.input(FocusInput::Up);
    assert_eq!(tour.focused(), FocusTarget::Support);

    // Opposite-axis wraparound is symmetric on the 2x2 grid.
    tour.input(FocusInput::Left);
    assert_eq!(tour.focused(), FocusTarget::Pass);
    tour.input(FocusInput::Up);
    assert_eq!(tour.focused(), FocusTarget::Results);
}

#[test]
fn focus_tour_preview_select_clear_and_back_reset() {
    let mut tour = FocusTour::default();

    tour.input(FocusInput::Select);
    assert_eq!(tour.preview(), Some("Support"));
    assert!(tour.is_previewing());
    assert!(tour.text_fallback().contains("Preview only: Support"));

    // Moving focus clears any active preview.
    tour.input(FocusInput::Down);
    assert_eq!(tour.focused(), FocusTarget::Details);
    assert_eq!(tour.preview(), None);
    assert!(!tour.is_previewing());

    tour.input(FocusInput::Select);
    assert_eq!(tour.preview(), Some("public proposal details"));
    assert!(
        tour.text_fallback()
            .contains("Preview only: public proposal details")
    );

    // Back resets focus to Support and clears preview.
    tour.input(FocusInput::Back);
    assert_eq!(tour.focused(), FocusTarget::Support);
    assert_eq!(tour.preview(), None);
    assert!(!tour.is_previewing());

    // Direct reset() matches Back behavior from Results.
    tour.input(FocusInput::Right);
    tour.input(FocusInput::Down);
    assert_eq!(tour.focused(), FocusTarget::Results);
    tour.input(FocusInput::Select);
    assert_eq!(tour.preview(), Some("published results"));

    tour.reset();
    assert_eq!(tour.focused(), FocusTarget::Support);
    assert_eq!(tour.preview(), None);
}
