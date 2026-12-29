//! Cross-platform Bevy presenter integration tests covering `provider`
//! (`Surface`, `SurfaceGrants`, `device_manifest`) and `focus`
//! (`FocusTarget`, `FocusTour`, `CompanionProjection` bounded approval TTL).
//!
//! Refs #13705, Refs #13706.

use std::time::Duration;

use id_bevy_presenter::focus::{CompanionProjection, FocusInput, FocusTarget, FocusTour};
use id_bevy_presenter::provider::{Surface, SurfaceGrants, device_manifest};
use id_bevy_presenter::{PRESENTER_LAG_BUDGET, SURFACE_SIZE, TICKS_PER_PRESS};

#[test]
fn surface_labels_and_grants_enforce_catalog_boundaries() {
    assert_eq!(SURFACE_SIZE, (640, 480));
    assert_eq!(PRESENTER_LAG_BUDGET, 8);
    assert_eq!(TICKS_PER_PRESS, 3);

    for surface in Surface::ALL {
        let label = surface.label();
        assert_eq!(Surface::from_label(label), Some(surface));
        assert!(!surface.provider().is_empty());
    }
    assert_eq!(Surface::from_label("unknown-surface"), None);

    let empty = SurfaceGrants::default();
    assert!(empty.is_empty());
    assert!(!empty.is_full());
    assert_eq!(empty.len(), 0);
    assert_eq!(empty.missing().len(), Surface::ALL.len());

    let full = SurfaceGrants::all();
    assert!(full.is_full());
    assert!(!full.is_empty());
    assert_eq!(full.len(), Surface::ALL.len());
    assert!(full.missing().is_empty());
    for surface in Surface::ALL {
        assert!(full.allows(surface));
    }

    let manifest = device_manifest(SURFACE_SIZE.0, SURFACE_SIZE.1);
    let debug_repr = format!("{manifest:?}");
    assert!(!debug_repr.is_empty());

    let unknown_grant = SurfaceGrants::from_granted_names(&["client.nonexistent".to_owned()]);
    assert!(unknown_grant.is_err());
}

#[test]
fn focus_tour_grid_navigation_preview_and_reset_are_deterministic() {
    let mut tour = FocusTour::default();
    assert_eq!(tour.focused(), FocusTarget::Support);
    assert!(!tour.is_previewing());
    assert!(tour.preview().is_none());

    tour.input(FocusInput::Right);
    assert_eq!(tour.focused(), FocusTarget::Pass);
    assert_eq!(tour.focused().label(), "Pass");

    tour.input(FocusInput::Down);
    assert_eq!(tour.focused(), FocusTarget::Results);
    assert_eq!(tour.focused().label(), "Results");

    tour.input(FocusInput::Left);
    assert_eq!(tour.focused(), FocusTarget::Details);
    assert_eq!(tour.focused().label(), "Details");

    tour.input(FocusInput::Select);
    assert!(tour.is_previewing());
    assert!(tour.preview().is_some());

    let fallback = tour.text_fallback();
    assert!(fallback.contains("Details"));

    tour.input(FocusInput::Back);
    assert_eq!(tour.focused(), FocusTarget::Support);
    assert!(!tour.is_previewing());
    assert!(tour.preview().is_none());

    tour.input(FocusInput::Right);
    tour.reset();
    assert_eq!(tour.focused(), FocusTarget::Support);
}

#[test]
fn companion_projection_enforces_bounded_approval_ttl_and_disconnect() {
    let mut proj = CompanionProjection::default();
    let t0 = Duration::from_secs(100);
    assert!(!proj.is_approved());
    assert!(!proj.is_authorised_at(t0));
    assert_eq!(proj.accepted_actions(), 0);
    assert!(proj.shared_projection_at(t0).is_none());
    assert!(!proj.action_at(t0));

    proj.approve_at(t0);
    assert!(proj.is_approved());
    assert!(proj.is_authorised_at(t0));
    assert_eq!(
        proj.approval_deadline(),
        Some(t0 + CompanionProjection::APPROVAL_TTL)
    );
    assert_eq!(
        proj.remaining_approval_at(t0 + Duration::from_secs(60)),
        Some(CompanionProjection::APPROVAL_TTL - Duration::from_secs(60))
    );
    assert!(proj.shared_projection_at(t0).is_some());

    assert!(proj.action_at(t0 + Duration::from_secs(10)));
    assert_eq!(proj.accepted_actions(), 1);

    let expired = t0 + CompanionProjection::APPROVAL_TTL;
    assert!(!proj.is_authorised_at(expired));
    assert_eq!(proj.remaining_approval_at(expired), None);
    assert!(!proj.action_at(expired));
    assert_eq!(proj.accepted_actions(), 1);

    proj.disconnect();
    assert!(!proj.is_approved());
    assert!(proj.approval_deadline().is_none());
    assert!(proj.shared_projection_at(t0).is_none());
}
