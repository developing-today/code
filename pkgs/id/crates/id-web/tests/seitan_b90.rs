#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use id_directory::directory::Directory;
use id_web::SeitanState;

#[test]
fn seitan_state_default_has_positive_window_and_unverified_accounts() {
    let state = SeitanState::default();
    assert!(state.window() > Duration::ZERO);
    assert!(!state.is_verified("alice"));
    assert!(!state.is_verified(""));
}

#[test]
fn seitan_state_new_preserves_configured_window() {
    let state = SeitanState::new(Directory::new(), Duration::from_secs(120));
    assert_eq!(state.window(), Duration::from_secs(120));
    assert!(!state.is_verified("bob"));
}

#[test]
fn seitan_state_clone_shares_window_and_verification_state() {
    let state = SeitanState::new(Directory::new(), Duration::from_secs(45));
    let cloned = state.clone();
    assert_eq!(cloned.window(), Duration::from_secs(45));
    assert!(!cloned.is_verified("carol"));
}
