//! Contract tests for `WANTS_PROTOCOL.md` §2 (`Enforced Limits` — `MAX_WANTS_BYTES` and
//! `MAX_ARGS_BYTES` exact byte ceilings):
//! - `MAX_WANTS_BYTES` (`65536`): a valid JSON document of exact length `65536` bytes is
//!   accepted, while `65537` bytes is rejected
//! - `MAX_ARGS_BYTES` (`8192`): a `request.args` object whose compact serialized JSON length
//!   is exact `8192` bytes is accepted, while `8193` bytes is rejected
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{MAX_ARGS_BYTES, MAX_WANTS_BYTES, parse_wants};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn max_wants_bytes_accepts_exact_65536_and_rejects_65537() -> TestResult {
    assert_eq!(MAX_WANTS_BYTES, 64 * 1024);

    let prefix = r#"{"v":1}"#;
    let pad = MAX_WANTS_BYTES.saturating_sub(prefix.len());
    let exact = format!("{prefix}{}", " ".repeat(pad));
    assert_eq!(exact.len(), MAX_WANTS_BYTES);
    assert!(parse_wants(&exact)?.requests.is_empty());

    let over = format!("{exact} ");
    assert_eq!(over.len(), MAX_WANTS_BYTES + 1);
    assert!(parse_wants(&over).is_err());
    Ok(())
}

#[test]
fn max_args_bytes_accepts_exact_8192_and_rejects_8193() -> TestResult {
    assert_eq!(MAX_ARGS_BYTES, 8 * 1024);

    // Compact JSON `{"k":"..."}` has 8 bytes of wrapper (`{"k":""}`).
    let wrapper_len = r#"{"k":""}"#.len();
    let exact_val = "x".repeat(MAX_ARGS_BYTES.saturating_sub(wrapper_len));
    let exact_args = serde_json::json!({"k": exact_val});
    assert_eq!(serde_json::to_vec(&exact_args)?.len(), MAX_ARGS_BYTES);

    let exact_doc = serde_json::json!({
        "v": 1,
        "requests": [{"id": "r0", "cap": "chat.say", "args": exact_args}],
    });
    assert_eq!(parse_wants(&exact_doc.to_string())?.requests.len(), 1);

    let over_val = "x".repeat(MAX_ARGS_BYTES.saturating_sub(wrapper_len) + 1);
    let over_args = serde_json::json!({"k": over_val});
    assert_eq!(serde_json::to_vec(&over_args)?.len(), MAX_ARGS_BYTES + 1);

    let over_doc = serde_json::json!({
        "v": 1,
        "requests": [{"id": "r0", "cap": "chat.say", "args": over_args}],
    });
    assert!(parse_wants(&over_doc.to_string()).is_err());
    Ok(())
}
