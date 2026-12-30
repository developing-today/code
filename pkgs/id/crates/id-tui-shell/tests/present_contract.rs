#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_tui_shell::present::{DIVERGED, NO_MESSAGES, NO_RECORDS, NO_VIEW, escape_free, project};
use id_tui_shell::session::Session;

#[test]
fn present_placeholders_and_escape_free_sanitization() {
    assert!(!NO_RECORDS.is_empty());
    assert!(!NO_VIEW.is_empty());
    assert!(!DIVERGED.is_empty());
    assert!(!NO_MESSAGES.is_empty());

    let clean = escape_free("hello \x1b[31mworld\x1b[0m!");
    assert!(!clean.contains('\x1b'));
    assert!(clean.contains("hello"));
    assert!(clean.contains("world"));
}

#[test]
fn project_empty_session_produces_non_empty_placeholder_panels() {
    let session = Session::new();
    let panels = project(&session);
    assert!(!panels.selector.is_empty());
    assert!(!panels.document.is_empty());
    assert!(!panels.chat.is_empty());
}
