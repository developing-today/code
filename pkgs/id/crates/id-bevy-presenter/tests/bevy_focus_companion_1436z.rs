//! Integration contract tests for `id_bevy_presenter::focus`.
//!
//! Covers `FocusTour` 2x2 grid navigation, preview lifecycle, text fallback
//! formatting, and `CompanionProjection` half-open approval TTL boundaries.

use std::time::Duration;

use id_bevy_presenter::focus::{CompanionProjection, FocusInput, FocusTarget, FocusTour};

#[test]
fn focus_target_labels_match_public_controls() {
    assert_eq!(FocusTarget::Support.label(), "Support");
    assert_eq!(FocusTarget::Pass.label(), "Pass");
    assert_eq!(FocusTarget::Details.label(), "Details");
    assert_eq!(FocusTarget::Results.label(), "Results");
}

#[test]
fn focus_tour_2x2_grid_wraps_in_all_four_directions() {
    let mut tour = FocusTour::default();
    assert_eq!(tour.focused(), FocusTarget::Support);
    assert!(!tour.is_previewing());
    assert_eq!(tour.preview(), None);

    tour.input(FocusInput::Right);
    assert_eq!(tour.focused(), FocusTarget::Pass);
    tour.input(FocusInput::Right);
    assert_eq!(tour.focused(), FocusTarget::Support);

    tour.input(FocusInput::Down);
    assert_eq!(tour.focused(), FocusTarget::Details);
    tour.input(FocusInput::Left);
    assert_eq!(tour.focused(), FocusTarget::Results);
    tour.input(FocusInput::Up);
    assert_eq!(tour.focused(), FocusTarget::Pass);
    tour.input(FocusInput::Left);
    assert_eq!(tour.focused(), FocusTarget::Support);
}

#[test]
fn focus_tour_preview_sets_updates_text_fallback_and_clears_on_move_or_back() {
    let mut tour = FocusTour::default();
    let initial_fallback = tour.text_fallback();
    assert!(initial_fallback.contains("Focus: Support"));
    assert!(!initial_fallback.contains("Preview only:"));

    tour.input(FocusInput::Down);
    tour.input(FocusInput::Select);
    assert_eq!(tour.focused(), FocusTarget::Details);
    assert!(tour.is_previewing());
    assert_eq!(tour.preview(), Some("public proposal details"));
    let preview_fallback = tour.text_fallback();
    assert!(preview_fallback.contains("Focus: Details"));
    assert!(preview_fallback.contains("Preview only: public proposal details"));

    tour.input(FocusInput::Right);
    assert_eq!(tour.focused(), FocusTarget::Results);
    assert!(!tour.is_previewing());
    assert_eq!(tour.preview(), None);

    tour.input(FocusInput::Select);
    assert_eq!(tour.preview(), Some("published results"));

    tour.input(FocusInput::Back);
    assert_eq!(tour.focused(), FocusTarget::Support);
    assert!(!tour.is_previewing());
    assert_eq!(tour.preview(), None);

    tour.input(FocusInput::Right);
    tour.input(FocusInput::Select);
    assert_eq!(tour.preview(), Some("Pass"));
    tour.reset();
    assert_eq!(tour.focused(), FocusTarget::Support);
    assert!(!tour.is_previewing());
}

#[test]
fn companion_projection_unapproved_state_rejects_actions_and_hides_projection() {
    let mut companion = CompanionProjection::default();
    assert!(!companion.is_approved());
    assert_eq!(companion.approval_deadline(), None);
    assert_eq!(companion.accepted_actions(), 0);
    assert!(!companion.is_authorised_at(Duration::ZERO));
    assert_eq!(companion.remaining_approval_at(Duration::ZERO), None);
    assert_eq!(companion.shared_projection_at(Duration::ZERO), None);
    assert!(!companion.action_at(Duration::ZERO));
    assert_eq!(companion.accepted_actions(), 0);
}

#[test]
fn companion_projection_enforces_half_open_approval_window_and_disconnect() {
    let mut companion = CompanionProjection::default();
    let approved_at = Duration::from_secs(100);
    let ttl = CompanionProjection::APPROVAL_TTL;
    let deadline = approved_at + ttl;
    assert_eq!(ttl, Duration::from_secs(300));

    companion.approve_at(approved_at);
    assert!(companion.is_approved());
    assert_eq!(companion.approval_deadline(), Some(deadline));

    // Before the approval instant: neither visible nor authorised.
    let before = Duration::from_secs(99);
    assert!(!companion.is_authorised_at(before));
    assert_eq!(companion.remaining_approval_at(before), None);
    assert_eq!(companion.shared_projection_at(before), None);
    assert!(!companion.action_at(before));

    // At the exact approval instant: visible and authorised with full TTL remaining.
    assert!(companion.is_authorised_at(approved_at));
    assert_eq!(companion.remaining_approval_at(approved_at), Some(ttl));
    assert_eq!(
        companion.shared_projection_at(approved_at),
        Some("Community garden schedule")
    );
    assert!(companion.action_at(approved_at));
    assert_eq!(companion.accepted_actions(), 1);

    // One nanosecond before deadline: still authorised.
    let just_before_end = deadline - Duration::from_nanos(1);
    assert!(companion.is_authorised_at(just_before_end));
    assert_eq!(
        companion.remaining_approval_at(just_before_end),
        Some(Duration::from_nanos(1))
    );
    assert!(companion.action_at(just_before_end));
    assert_eq!(companion.accepted_actions(), 2);

    // At exact deadline: action denied, remaining None, projection remains visible.
    assert!(!companion.is_authorised_at(deadline));
    assert_eq!(companion.remaining_approval_at(deadline), None);
    assert!(!companion.action_at(deadline));
    assert_eq!(companion.accepted_actions(), 2);
    assert_eq!(
        companion.shared_projection_at(deadline),
        Some("Community garden schedule")
    );

    // Re-approval extends the window while preserving accepted_actions count.
    let renewed_at = deadline + Duration::from_secs(10);
    companion.approve_at(renewed_at);
    assert_eq!(companion.approval_deadline(), Some(renewed_at + ttl));
    assert!(companion.action_at(renewed_at));
    assert_eq!(companion.accepted_actions(), 3);

    // Disconnect revokes approval and hides projection, preserving action counter.
    companion.disconnect();
    assert!(!companion.is_approved());
    assert_eq!(companion.approval_deadline(), None);
    assert!(!companion.is_authorised_at(renewed_at));
    assert_eq!(companion.shared_projection_at(renewed_at), None);
    assert!(!companion.action_at(renewed_at));
    assert_eq!(companion.accepted_actions(), 3);
}
