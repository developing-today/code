use fleet_bridge::{
    BridgeError, EXIT_HTTP, EXIT_OK, EXIT_TRANSPORT, EXIT_USAGE, USAGE, WORK_RULE, verb_usage,
};

#[test]
fn bridge_exit_codes_and_error_mapping() {
    assert_eq!(EXIT_OK, 0);
    assert_eq!(EXIT_USAGE, 2);
    assert_eq!(EXIT_TRANSPORT, 3);
    assert_eq!(EXIT_HTTP, 4);

    assert_eq!(
        BridgeError::Usage("bad flag".into()).exit_code(),
        EXIT_USAGE
    );
    assert_eq!(
        BridgeError::Transport("timeout".into()).exit_code(),
        EXIT_TRANSPORT
    );
    assert_eq!(
        BridgeError::Http {
            status: 503,
            message: "unavailable".into(),
        }
        .exit_code(),
        EXIT_HTTP
    );
}

#[test]
fn bridge_usage_and_work_rule_contract() {
    assert!(WORK_RULE.contains("Task it or queue it."));
    assert!(USAGE.contains("usage: fleet bridge <verb>"));
    assert!(verb_usage("send").is_some());
    assert!(verb_usage("definitely-not-a-verb").is_none());
}
