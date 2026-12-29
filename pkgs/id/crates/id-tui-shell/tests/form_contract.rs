#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_tui_shell::form::{ANSWER_HINT, CANCEL, active, is_answer};
use id_tui_shell::session::Session;

#[test]
fn form_constants_and_empty_session_behave_consistently() {
    assert_eq!(CANCEL, "/cancel");
    assert!(!ANSWER_HINT.is_empty());

    let session = Session::new();
    assert!(active(&session).is_none());
}

#[test]
fn is_answer_distinguishes_cancel_and_assignments_from_chat() {
    assert!(is_answer("/cancel"));
    // Current contract (id_tui_shell::form::is_answer): an answer is
    // /cancel or a JSON object line ({"action": ..., "values": {...}});
    // the old key=value form is chat, not an answer.
    assert!(is_answer("{\"action\":\"submit\",\"values\":{}}"));
    assert!(!is_answer("name=alice"));
    assert!(!is_answer("hello everyone"));
    assert!(!is_answer(""));
}
