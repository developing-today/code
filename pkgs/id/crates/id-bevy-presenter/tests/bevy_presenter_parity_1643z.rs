//! CompanionProjection TTL approval/expiry/disconnect and SurfaceGrants
//! capability-surface parity tests for `id-bevy-presenter`
//! (Refs #5781, Refs #13705).

use std::time::Duration;

use id_bevy_presenter::focus::CompanionProjection;
use id_bevy_presenter::provider::{Surface, SurfaceGrants};

#[test]
fn companion_projection_enforces_approval_ttl_and_clears_on_disconnect() {
    let mut proj = CompanionProjection::default();
    let t0 = Duration::from_secs(100);

    assert!(!proj.is_approved());
    assert!(!proj.is_authorised_at(t0));
    assert!(!proj.action_at(t0));
    assert_eq!(proj.accepted_actions(), 0);
    assert_eq!(proj.shared_projection_at(t0), None);

    proj.approve_at(t0);
    assert!(proj.is_approved());
    assert!(proj.is_authorised_at(t0 + Duration::from_secs(1)));
    assert_eq!(
        proj.approval_deadline(),
        Some(t0 + CompanionProjection::APPROVAL_TTL)
    );
    assert!(
        proj.remaining_approval_at(t0 + Duration::from_secs(10))
            .is_some()
    );
    assert!(proj.action_at(t0 + Duration::from_secs(10)));
    assert_eq!(proj.accepted_actions(), 1);
    assert!(
        proj.shared_projection_at(t0 + Duration::from_secs(10))
            .is_some()
    );

    // After TTL expires, actions are denied. The fixed shared projection
    // stays visible past expiry on current main (focus.rs docs): only a
    // disconnect hides it.
    let expired = t0 + CompanionProjection::APPROVAL_TTL;
    assert!(!proj.is_authorised_at(expired));
    assert!(!proj.action_at(expired));
    assert_eq!(
        proj.shared_projection_at(expired),
        Some("Community garden schedule")
    );

    // Re-approve then disconnect explicitly revokes approval.
    proj.approve_at(expired + Duration::from_secs(1));
    assert!(proj.is_approved());
    proj.disconnect();
    assert!(!proj.is_approved());
    assert_eq!(proj.approval_deadline(), None);
    assert_eq!(proj.shared_projection_at(expired), None);
}

#[test]
fn surface_grants_all_and_surface_label_roundtrips_stay_consistent() {
    let all = SurfaceGrants::all();
    assert!(!all.is_empty());
    assert!(all.is_full());
    assert_eq!(all.len(), Surface::ALL.len());
    assert!(all.missing().is_empty());

    for surface in Surface::ALL {
        assert!(all.allows(surface));
        assert!(!surface.provider().is_empty());
        assert_eq!(Surface::from_label(surface.label()), Some(surface));
    }
    assert_eq!(Surface::from_label("nonexistent-surface"), None);
}
