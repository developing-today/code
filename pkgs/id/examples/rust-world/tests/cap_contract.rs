//! Contract tests for `plaza_sdk::cap::CapSession` (`../src/cap.rs`) against
//! the Plaza guest ABI v1 capability protocol (`../roc-world/ABI.md`,
//! `## Capability protocol`): sequential request IDs, `time.now` / `chat.say`
//! JSON request envelopes, and replay-safe `from_pending` counter resumption.

use plaza_sdk::cap::CapSession;

#[test]
fn cap_session_issues_sequential_ids_and_builds_request_docs() {
    let mut sess = CapSession::new();
    assert!(sess.pending().is_empty());

    let now_doc = sess.now_request();
    assert_eq!(now_doc, r#"{"id":"r0","cap":"time.now"}"#);

    let chat_doc = sess.chat_request("hello");
    assert_eq!(
        chat_doc,
        r#"{"id":"r1","cap":"chat.say","args":{"text":"hello"}}"#
    );

    assert_eq!(
        sess.pending(),
        &[
            ("r0".to_string(), "time.now".to_string()),
            ("r1".to_string(), "chat.say".to_string()),
        ]
    );
}

#[test]
fn cap_session_from_pending_resumes_after_highest_id() {
    let mut sess = CapSession::from_pending(vec![
        ("r2".to_string(), "world.info".to_string()),
        ("r7".to_string(), "players.list".to_string()),
    ]);
    let next_id = sess.issue("time.now");
    assert_eq!(next_id, "r8");
}
