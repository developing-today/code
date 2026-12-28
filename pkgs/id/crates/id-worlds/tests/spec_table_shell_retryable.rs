//! Spec table (#20793): revision 30 of `pkgs/id/contract/shell-contract.v1.json`,
//! at 662f321635e08ec143f1ec76f5e6fdf4eabd5a35, declares
//! `server_frames.error.fields.retryable` as `bool?`.
//! The parser's short-field grammar makes `?` optional and nullable.
//! Covers only the retry hint's wire shape, not whether an operation is retryable.

use id_worlds::shell_contract::ShellContract;
use serde_json::{Value, json};

#[test]
fn optional_retryable_field_accepts_only_boolean_or_null() -> Result<(), String> {
    let contract = ShellContract::embedded()?;
    let cases = [
        ("missing", None, true),
        ("null", Some(Value::Null), true),
        ("true", Some(json!(true)), true),
        ("false", Some(json!(false)), true),
        ("string", Some(json!("true")), false),
        ("number", Some(json!(1)), false),
        ("array", Some(json!([])), false),
        ("object", Some(json!({})), false),
    ];

    for (name, retryable, accepts) in cases {
        let mut frame = json!({"type": "error", "message": "temporarily unavailable"});
        if let Some(value) = retryable {
            frame["retryable"] = value;
        }
        match (accepts, contract.check_server_frame(&frame)) {
            (true, Ok(kind)) => assert_eq!(kind, "error", "{name}"),
            (false, Err(reason)) => {
                assert_eq!(reason, "`error.retryable` must be a boolean", "{name}");
            }
            (wanted, result) => {
                return Err(format!(
                    "{name}: expected acceptance={wanted}, got {result:?}"
                ));
            }
        }
    }
    Ok(())
}
