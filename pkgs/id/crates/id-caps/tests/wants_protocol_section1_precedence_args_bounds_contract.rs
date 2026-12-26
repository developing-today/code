//! Contract tests pinning `WANTS_PROTOCOL.md` §1 (`Document Schema (parse_wants)`):
//!
//! 1. Omitted optional fields (`{}`, `{"v":1}`, empty arrays) produce `Wants::default()`,
//!    and omitted `args` vs explicit `null` vs explicit `{}` preserve exact `Value` shapes.
//! 2. Cross-section and per-request diagnostic precedence when multiple schema defects
//!    coexist in one document (`v` -> `subscribe` -> `requests` -> interval counts).
//! 3. Exact per-request `MAX_ARGS_BYTES` (8,192) boundary for ASCII and multi-byte UTF-8,
//!    and independence of `MAX_ARGS_BYTES` across multiple requests within `MAX_WANTS_BYTES`.

use id_caps::world_caps::{MAX_ARGS_BYTES, MAX_WANTS_BYTES, Request, Wants, parse_wants};
use serde_json::{Value, json};

fn to_json_text(value: &Value, label: &str) -> Result<String, String> {
    serde_json::to_string(value).map_err(|err| format!("{label}: failed to serialize JSON: {err}"))
}

fn expect_err_contains(doc: &str, expected_substring: &str, label: &str) -> Result<(), String> {
    match parse_wants(doc) {
        Ok(parsed) => Err(format!(
            "{label}: expected parse_wants error containing {expected_substring:?}, got Ok({parsed:?})"
        )),
        Err(err) => {
            let msg = format!("{err}");
            if msg.contains(expected_substring) {
                Ok(())
            } else {
                Err(format!(
                    "{label}: expected error containing {expected_substring:?}, got {msg:?}"
                ))
            }
        }
    }
}

#[test]
fn optional_top_level_fields_and_request_args_null_vs_empty_object() -> Result<(), String> {
    let empty_docs = [
        "{}",
        r#"{"v":1}"#,
        r#"{"subscribe":[]}"#,
        r#"{"requests":[]}"#,
        r#"{"v":1,"subscribe":[],"requests":[]}"#,
    ];

    for doc in empty_docs {
        let parsed = parse_wants(doc).map_err(|err| format!("{doc}: unexpected error: {err}"))?;
        assert_eq!(parsed, Wants::default());
        assert!(parsed.caps().is_empty());
    }

    let doc = r#"{
        "v": 1,
        "requests": [
            {"id": "omitted", "cap": "players"},
            {"id": "explicit-null", "cap": "players", "args": null},
            {"id": "empty-obj", "cap": "players", "args": {}}
        ]
    }"#;
    let parsed = parse_wants(doc).map_err(|err| format!("args normalization failed: {err}"))?;
    assert_eq!(
        parsed.requests,
        vec![
            Request {
                id: String::from("omitted"),
                cap: String::from("players"),
                args: Value::Null,
            },
            Request {
                id: String::from("explicit-null"),
                cap: String::from("players"),
                args: Value::Null,
            },
            Request {
                id: String::from("empty-obj"),
                cap: String::from("players"),
                args: json!({}),
            },
        ]
    );
    assert_ne!(
        parsed.requests.get(1).map(|req| &req.args),
        parsed.requests.get(2).map(|req| &req.args)
    );

    Ok(())
}

#[test]
fn parse_wants_enforces_deterministic_cross_field_and_per_request_precedence() -> Result<(), String>
{
    // v is checked before subscribe and requests.
    expect_err_contains(
        r#"{"v":2,"subscribe":"bad","requests":"bad"}"#,
        "unsupported wants version 2",
        "v-before-subscribe-requests",
    )?;

    // subscribe is checked before requests.
    expect_err_contains(
        r#"{"v":1,"subscribe":"bad","requests":"bad"}"#,
        "wants.subscribe must be an array",
        "subscribe-before-requests",
    )?;

    // requests entry count is checked before per-entry validation.
    let sixty_five_non_objects = format!(r#"{{"requests":[{}]}}"#, vec!["1"; 65].join(","));
    expect_err_contains(
        &sixty_five_non_objects,
        "wants has more than 64 requests",
        "requests-len-before-element-type",
    )?;

    // Per-request order: object -> id -> cap -> id bounds -> cap bounds -> duplicate id -> args type -> args size.
    expect_err_contains(
        r#"{"requests":[42]}"#,
        "a request must be an object",
        "req-must-be-object",
    )?;
    expect_err_contains(
        r#"{"requests":[{"cap":123,"args":123}]}"#,
        "a request needs a string id",
        "req-id-before-cap",
    )?;
    expect_err_contains(
        r#"{"requests":[{"id":"","cap":123,"args":123}]}"#,
        "a request needs a string cap",
        "req-cap-presence-before-id-bounds",
    )?;
    expect_err_contains(
        r#"{"requests":[{"id":"bad\nid","cap":"","args":123}]}"#,
        "request id must be 1 to 64 bytes without control characters",
        "req-id-bounds-before-cap-bounds",
    )?;
    expect_err_contains(
        r#"{"requests":[{"id":"dup","cap":"players"},{"id":"dup","cap":"","args":123}]}"#,
        "request cap must be 1 to 64 bytes",
        "req-cap-bounds-before-dup-id",
    )?;
    expect_err_contains(
        r#"{"requests":[{"id":"dup","cap":"players"},{"id":"dup","cap":"players","args":123}]}"#,
        "duplicate request id",
        "req-dup-id-before-args-type",
    )?;

    // requests validation runs before MAX_TICK_INTERVALS / MAX_LOC_WATCHES enforcement.
    expect_err_contains(
        r#"{
            "subscribe":["time.tick:1","time.tick:2","time.tick:3","time.tick:4","time.tick:5"],
            "requests":[{"id":"r1","cap":"players","args":[1,2]}]
        }"#,
        "request args must be a JSON object or null, not an array",
        "requests-before-tick-budget",
    )?;

    Ok(())
}

#[test]
fn max_args_bytes_enforces_exact_utf8_byte_ceiling_per_request() -> Result<(), String> {
    // Compact JSON for {"k":"<payload>"} has 8 bytes of framing: {"k":""}
    let ascii_exact = "a".repeat(MAX_ARGS_BYTES - 8);
    let doc_ascii_exact = to_json_text(
        &json!({
            "v": 1,
            "requests": [{"id": "ascii-ok", "cap": "chat.say", "args": {"k": ascii_exact}}]
        }),
        "ascii-exact",
    )?;
    let parsed_ascii =
        parse_wants(&doc_ascii_exact).map_err(|err| format!("ascii exact failed: {err}"))?;
    assert_eq!(parsed_ascii.requests.len(), 1);

    let ascii_over = "a".repeat(MAX_ARGS_BYTES - 7);
    let doc_ascii_over = to_json_text(
        &json!({
            "v": 1,
            "requests": [{"id": "ascii-over", "cap": "chat.say", "args": {"k": ascii_over}}]
        }),
        "ascii-over",
    )?;
    expect_err_contains(
        &doc_ascii_over,
        "request args exceed 8192 bytes",
        "ascii-over-8192",
    )?;

    // 3-byte UTF-8 character '€': 2728 * 3 = 8184 bytes + 8 bytes framing = 8192 bytes exact.
    let utf8_exact = "€".repeat((MAX_ARGS_BYTES - 8) / 3);
    let doc_utf8_exact = to_json_text(
        &json!({
            "v": 1,
            "requests": [{"id": "utf8-ok", "cap": "chat.say", "args": {"k": utf8_exact}}]
        }),
        "utf8-exact",
    )?;
    let parsed_utf8 =
        parse_wants(&doc_utf8_exact).map_err(|err| format!("utf8 exact failed: {err}"))?;
    assert_eq!(parsed_utf8.requests.len(), 1);

    let utf8_over = "€".repeat(((MAX_ARGS_BYTES - 8) / 3) + 1);
    let doc_utf8_over = to_json_text(
        &json!({
            "v": 1,
            "requests": [{"id": "utf8-over", "cap": "chat.say", "args": {"k": utf8_over}}]
        }),
        "utf8-over",
    )?;
    expect_err_contains(
        &doc_utf8_over,
        "request args exceed 8192 bytes",
        "utf8-over-8192",
    )?;

    // MAX_ARGS_BYTES applies per request, not cumulatively across requests (while total <= MAX_WANTS_BYTES).
    let chunk = "b".repeat(600);
    let multi_reqs: Vec<Value> = (0..20)
        .map(|idx| json!({"id": format!("r{idx}"), "cap": "chat.say", "args": {"k": chunk}}))
        .collect();
    let multi_doc = to_json_text(&json!({"v": 1, "requests": multi_reqs}), "multi-doc")?;
    assert!(multi_doc.len() > MAX_ARGS_BYTES);
    assert!(multi_doc.len() <= MAX_WANTS_BYTES);
    let parsed_multi =
        parse_wants(&multi_doc).map_err(|err| format!("multi-request args failed: {err}"))?;
    assert_eq!(parsed_multi.requests.len(), 20);

    Ok(())
}
