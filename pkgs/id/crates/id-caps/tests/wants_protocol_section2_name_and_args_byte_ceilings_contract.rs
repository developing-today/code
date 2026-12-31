//! Contract tests for `WANTS_PROTOCOL.md` §2 (`Enforced Limits` — `MAX_NAME_BYTES` and
//! `MAX_ARGS_BYTES` exact boundary behavior in `parse_wants`):
//! - `MAX_NAME_BYTES` (`64`): request `id`, request `cap`, and `subscribe[]` spec strings accept
//!   exact 64-byte values and reject 65-byte values
//! - `MAX_ARGS_BYTES` (`8192`): serialized `requests[].args` accepts exact 8192-byte JSON objects
//!   and rejects 8193-byte JSON objects
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{MAX_ARGS_BYTES, MAX_NAME_BYTES, parse_wants};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn parse_wants_enforces_exact_max_name_bytes_across_id_cap_and_subscribe() -> TestResult {
    assert_eq!(MAX_NAME_BYTES, 64);

    let ok_name = "a".repeat(MAX_NAME_BYTES);
    let over_name = "a".repeat(MAX_NAME_BYTES + 1);

    let ok_doc = serde_json::json!({
        "v": 1,
        "subscribe": [ok_name],
        "requests": [{"id": ok_name, "cap": ok_name}]
    });
    let parsed = parse_wants(&ok_doc.to_string())?;
    assert_eq!(parsed.subscribe.len(), 1);
    assert_eq!(parsed.requests.len(), 1);

    let over_id = serde_json::json!({"requests": [{"id": over_name, "cap": "time.now"}]});
    assert!(parse_wants(&over_id.to_string()).is_err());

    let over_cap = serde_json::json!({"requests": [{"id": "r1", "cap": over_name}]});
    assert!(parse_wants(&over_cap.to_string()).is_err());

    let over_sub = serde_json::json!({"subscribe": [over_name]});
    assert!(parse_wants(&over_sub.to_string()).is_err());
    Ok(())
}

#[test]
fn parse_wants_enforces_exact_max_args_bytes_boundary() -> TestResult {
    assert_eq!(MAX_ARGS_BYTES, 8 * 1024);

    // Compact JSON `{"a":"..."}` has 8 wrapper bytes around the string payload.
    let exact_payload = "x".repeat(MAX_ARGS_BYTES - 8);
    let exact_args = serde_json::json!({"a": exact_payload});
    assert_eq!(exact_args.to_string().len(), MAX_ARGS_BYTES);
    let ok_doc = serde_json::json!({
        "requests": [{"id": "r1", "cap": "chat.say", "args": exact_args}]
    });
    assert_eq!(parse_wants(&ok_doc.to_string())?.requests.len(), 1);

    let over_payload = "x".repeat(MAX_ARGS_BYTES - 7);
    let over_args = serde_json::json!({"a": over_payload});
    assert_eq!(over_args.to_string().len(), MAX_ARGS_BYTES + 1);
    let bad_doc = serde_json::json!({
        "requests": [{"id": "r2", "cap": "chat.say", "args": over_args}]
    });
    assert!(parse_wants(&bad_doc.to_string()).is_err());
    Ok(())
}
