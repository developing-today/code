//! Integration tests for `id-bevy-presenter` focus tour, companion projection, and script parser.
//!
//! Exercises the deterministic 2x2 `FocusTour` navigation grid, text fallback formatting,
//! `CompanionProjection` half-open TTL approval window and disconnect revocation,
//! and `parse_script` key/gamepad mappings.

use std::error::Error;
use std::time::Duration;

use bevy::prelude::{GamepadButton, KeyCode};
use id_bevy_presenter::focus::{CompanionProjection, FocusInput, FocusTarget, FocusTour};
use id_bevy_presenter::{Press, parse_script};

#[test]
fn focus_tour_navigates_two_by_two_grid_and_resets_preview() {
    let mut tour = FocusTour::default();
    assert_eq!(tour.focused(), FocusTarget::Support);
    assert_eq!(tour.focused().label(), "Support");
    assert!(!tour.is_previewing());
    assert_eq!(tour.preview(), None);

    tour.input(FocusInput::Right);
    assert_eq!(tour.focused(), FocusTarget::Pass);
    assert_eq!(tour.focused().label(), "Pass");

    tour.input(FocusInput::Down);
    assert_eq!(tour.focused(), FocusTarget::Results);
    assert_eq!(tour.focused().label(), "Results");

    tour.input(FocusInput::Select);
    assert!(tour.is_previewing());
    assert_eq!(tour.preview(), Some("published results"));
    let fallback = tour.text_fallback();
    assert!(fallback.contains("Focus: Results"));
    assert!(fallback.contains("Preview only: published results"));

    // Moving clears any active preview.
    tour.input(FocusInput::Left);
    assert_eq!(tour.focused(), FocusTarget::Details);
    assert_eq!(tour.focused().label(), "Details");
    assert!(!tour.is_previewing());
    assert_eq!(tour.preview(), None);

    tour.input(FocusInput::Select);
    assert_eq!(tour.preview(), Some("public proposal details"));

    tour.input(FocusInput::Back);
    assert_eq!(tour.focused(), FocusTarget::Support);
    assert!(!tour.is_previewing());
    assert!(!tour.text_fallback().contains("Preview only:"));

    tour.input(FocusInput::Down);
    assert_eq!(tour.focused(), FocusTarget::Details);
    tour.reset();
    assert_eq!(tour.focused(), FocusTarget::Support);
    assert_eq!(tour.preview(), None);
}

#[test]
fn companion_projection_enforces_half_open_ttl_and_disconnect_hides_view() {
    let mut projection = CompanionProjection::default();
    assert!(!projection.is_approved());
    assert_eq!(projection.approval_deadline(), None);
    assert_eq!(projection.accepted_actions(), 0);
    assert_eq!(projection.shared_projection_at(Duration::ZERO), None);
    assert!(!projection.action_at(Duration::ZERO));

    let start = Duration::from_secs(10);
    projection.approve_at(start);
    assert!(projection.is_approved());
    let deadline = start + CompanionProjection::APPROVAL_TTL;
    assert_eq!(projection.approval_deadline(), Some(deadline));

    // Before approval instant: neither visible nor authorised.
    assert_eq!(
        projection.shared_projection_at(Duration::from_secs(9)),
        None
    );
    assert!(!projection.is_authorised_at(Duration::from_secs(9)));
    assert_eq!(
        projection.remaining_approval_at(Duration::from_secs(9)),
        None
    );

    // At approval instant: visible and authorised.
    assert_eq!(
        projection.shared_projection_at(start),
        Some("Community garden schedule")
    );
    assert!(projection.is_authorised_at(start));
    assert_eq!(
        projection.remaining_approval_at(start),
        Some(CompanionProjection::APPROVAL_TTL)
    );
    assert!(projection.action_at(start));
    assert_eq!(projection.accepted_actions(), 1);

    // One second before deadline: still authorised with 1s remaining.
    let just_before = deadline - Duration::from_secs(1);
    assert!(projection.is_authorised_at(just_before));
    assert_eq!(
        projection.remaining_approval_at(just_before),
        Some(Duration::from_secs(1))
    );
    assert!(projection.action_at(just_before));
    assert_eq!(projection.accepted_actions(), 2);

    // At deadline (half-open): actions denied, projection remains visible until disconnect.
    assert!(!projection.is_authorised_at(deadline));
    assert_eq!(projection.remaining_approval_at(deadline), None);
    assert!(!projection.action_at(deadline));
    assert_eq!(projection.accepted_actions(), 2);
    assert_eq!(
        projection.shared_projection_at(deadline),
        Some("Community garden schedule")
    );

    // Disconnect revokes approval and hides projection.
    projection.disconnect();
    assert!(!projection.is_approved());
    assert_eq!(projection.approval_deadline(), None);
    assert_eq!(projection.shared_projection_at(deadline), None);
    assert!(!projection.action_at(start));
}

#[test]
fn parse_script_maps_keyboard_and_dpad_and_rejects_unknown_chars() -> Result<(), Box<dyn Error>> {
    let parsed = parse_script("RLUDrlud").map_err(|bad| format!("unexpected bad char: {bad}"))?;
    assert_eq!(
        parsed,
        vec![
            Press::Key(KeyCode::ArrowRight),
            Press::Key(KeyCode::ArrowLeft),
            Press::Key(KeyCode::ArrowUp),
            Press::Key(KeyCode::ArrowDown),
            Press::Pad(GamepadButton::DPadRight),
            Press::Pad(GamepadButton::DPadLeft),
            Press::Pad(GamepadButton::DPadUp),
            Press::Pad(GamepadButton::DPadDown),
        ]
    );

    assert_eq!(parse_script(""), Ok(Vec::new()));
    assert_eq!(parse_script("RX"), Err('X'));
    assert_eq!(parse_script(" "), Err(' '));
    Ok(())
}
