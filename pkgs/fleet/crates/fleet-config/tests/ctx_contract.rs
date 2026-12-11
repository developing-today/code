use fleet_config::ctx::{
    Ctx, HEADER_PREFIX, MAX_VALUE_LEN, PREFIX, VARS, valid_value, var_by_env, var_by_header,
};

#[test]
fn ctx_var_table_and_case_insensitive_header_lookup() {
    assert_eq!(PREFIX, "FLEET_CTX_");
    assert_eq!(HEADER_PREFIX, "X-Fleet-Ctx-");
    assert_eq!(MAX_VALUE_LEN, 256);
    assert!(!VARS.is_empty());
    assert_eq!(VARS[0].env, "FLEET_CTX_ID");

    let by_env = var_by_env("FLEET_CTX_TASK_ID").expect("task id var");
    let by_hdr = var_by_header("x-fleet-ctx-task-id").expect("case-insensitive header lookup");
    assert_eq!(by_env, by_hdr);
    assert!(var_by_env("FLEET_CTX_UNKNOWN_SMUGGLE").is_none());
}

#[test]
fn ctx_value_grammar_and_from_pairs_drop_invalid_or_unknown() {
    assert!(valid_value("task-10192"));
    assert!(valid_value("cron/muse/opencode"));
    assert!(!valid_value(""));
    assert!(!valid_value("has space"));
    assert!(!valid_value("bad$shell"));
    assert!(!valid_value(&"a".repeat(MAX_VALUE_LEN + 1)));

    let c1 = Ctx::from_pairs([
        ("FLEET_CTX_ID", "task-10192"),
        ("FLEET_CTX_ORIGIN", "bad value with space"),
        ("FLEET_CTX_SMUGGLED", "ignored"),
    ]);
    let c2 = Ctx::from_pairs([("FLEET_CTX_ID", "task-10192")]);
    assert_eq!(c1, c2);
}
