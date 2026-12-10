//! Contract tests for `fleet_agent::shell`.

use fleet_agent::shell::{
    ACTIONS_DEFAULT_TIMEOUT_SECS, ACTIONS_POLL_SECS, BUILD_TIMEOUT_SECS, DEFAULT_TIMEOUT_SECS,
    Plan, Target, USAGE, sh_quote, sh_quote_always, shell_string,
};

#[test]
fn target_ids_and_plan_json() {
    assert_eq!(Target::Local.id(), "local");
    assert_eq!(Target::Laptop.id(), "laptop");
    assert_eq!(Target::Codespace("cs-1".to_string()).id(), "codespace");
    assert_eq!(
        Target::Actions("developing-today/code".to_string()).id(),
        "actions"
    );

    let plan = Plan {
        target: Target::Codespace("cs-main".to_string()),
        program: "fleet".to_string(),
        args: vec!["status".to_string()],
        because: "explicit codespace target".to_string(),
    };
    let json = plan.to_json();
    assert_eq!(json["target"], "codespace");
    assert_eq!(json["codespace"], "cs-main");
    assert!(json["repo"].is_null());
    assert_eq!(json["program"], "fleet");
}

#[test]
fn quoting_helpers_and_timeout_constants() {
    assert!(!USAGE.is_empty());
    assert_eq!(DEFAULT_TIMEOUT_SECS, 120);
    assert_eq!(BUILD_TIMEOUT_SECS, 3600);
    assert_eq!(ACTIONS_POLL_SECS, 15);
    assert_eq!(ACTIONS_DEFAULT_TIMEOUT_SECS, BUILD_TIMEOUT_SECS);

    assert_eq!(sh_quote("plain_word"), "plain_word");
    assert!(sh_quote("two words").starts_with('\''));
    assert!(sh_quote_always("plain").starts_with('\''));
    assert!(sh_quote_always("plain").ends_with('\''));

    let joined = shell_string(&["echo".to_string(), "hello world".to_string()]);
    assert!(joined.starts_with("echo "));
    assert!(joined.contains("hello world"));
}
