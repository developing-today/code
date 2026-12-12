#![cfg(feature = "client")]

use fleet_queue::needs_user::{
    ALERTS_INTAKE_TOKEN_SECRET, BlockNeedsUser, DEFAULT_ALERTS_URL, NeedsUserOption,
    build_throat_body,
};

#[test]
fn needs_user_constants_are_pinned() {
    assert_eq!(
        ALERTS_INTAKE_TOKEN_SECRET,
        "pm-aggregator.alerts-intake-token"
    );
    assert_eq!(DEFAULT_ALERTS_URL, "http://127.0.0.1:4870/api/alerts");
}

#[test]
fn build_throat_body_serializes_ledger_question_options_and_links() {
    let block = BlockNeedsUser {
        ledger_id: "ledger-10192".to_string(),
        question: "Approve merge window?".to_string(),
        context: Some("All contract tests staged".to_string()),
        options: vec![
            NeedsUserOption {
                id: "approve".to_string(),
                label: "Approve".to_string(),
            },
            NeedsUserOption {
                id: "hold".to_string(),
                label: "Hold".to_string(),
            },
        ],
        links: vec!["https://github.com/developing-today/code/issues/10192".to_string()],
        blocker: "waiting for operator approval".to_string(),
    };
    let body = build_throat_body(&block);
    let text = body.to_string();
    assert!(text.contains("ledger-10192"));
    assert!(text.contains("Approve merge window?"));
    assert!(text.contains("All contract tests staged"));
}
