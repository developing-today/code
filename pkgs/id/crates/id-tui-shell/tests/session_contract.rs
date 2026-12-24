#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_tui_shell::session::Session;

#[test]
fn new_session_starts_clean_and_begin_reconnect_preserves_sequence() {
    let mut session = Session::new();
    assert_eq!(session.last_sequence(), 0);
    assert!(session.resume_token().is_none());
    assert!(!session.diverged());
    assert!(session.events().is_empty());
    assert!(session.view().is_none());
    assert!(session.records().is_none());
    assert!(session.last_form_status().is_none());
    assert!(session.participants().is_empty());

    session.begin_reconnect();
    assert_eq!(session.last_sequence(), 0);
    assert!(!session.diverged());
}
