//! Contract tests for `WANTS_PROTOCOL.md` Section 1 (`parse_wants`),
//! pinning silent ignoring of unknown top-level and per-request keys,
//! input-order preservation for `requests`, `subscribe`/`requests` element
//! type and byte-length checks, `id` vs `cap`/`subscribe` control-character
//! asymmetry, duplicate request `id` rejection, and compact re-serialized
//! `args` byte-bound whitespace immunity.

use anyhow::{Result, anyhow};
use id_caps::world_caps::{MAX_ARGS_BYTES, MAX_NAME_BYTES, Subscription, parse_wants};

fn expect_parse_err(doc: &str, expected_substring: &str) -> Result<()> {
    match parse_wants(doc) {
        Ok(_) => Err(anyhow!(
            "expected parse_wants to fail containing {expected_substring:?} for {doc:?}"
        )),
        Err(err) => {
            let rendered = format!("{err:#}");
            assert!(
                rendered.contains(expected_substring),
                "unexpected error message: {rendered:?} (expected substring {expected_substring:?})"
            );
            Ok(())
        }
    }
}

#[test]
fn unknown_top_level_and_per_request_keys_are_ignored_while_preserving_order() -> Result<()> {
    let doc = r#"{
        "v": 1,
        "extra_top": {"nested": [1, 2, 3]},
        "subscribe": ["players"],
        "requests": [
            {"id": "second", "cap": "chat.say", "extra_req": true, "args": {"text": "b"}},
            {"id": "first", "cap": "chat.say", "unknown_num": 99}
        ]
    }"#;
    let wants = parse_wants(doc)?;
    assert_eq!(wants.subscribe.len(), 1);
    assert!(wants.subscribe.contains(&Subscription::Players));
    assert_eq!(wants.requests.len(), 2);
    assert_eq!(wants.requests[0].id, "second");
    assert_eq!(wants.requests[1].id, "first");
    assert!(wants.requests[1].args.is_null());
    Ok(())
}

#[test]
fn subscribe_entries_require_non_empty_strings_within_max_name_bytes() -> Result<()> {
    expect_parse_err(
        r#"{"subscribe":[123]}"#,
        "wants.subscribe entries must be strings",
    )?;
    expect_parse_err(
        r#"{"subscribe":[null]}"#,
        "wants.subscribe entries must be strings",
    )?;
    expect_parse_err(r#"{"subscribe":[""]}"#, "subscription spec must be 1 to")?;

    let too_long = "s".repeat(MAX_NAME_BYTES + 1);
    let doc_long = format!(r#"{{"subscribe":["{too_long}"]}}"#);
    expect_parse_err(&doc_long, "subscription spec must be 1 to")?;

    let exact_max = "s".repeat(MAX_NAME_BYTES);
    let doc_exact = format!(r#"{{"subscribe":["{exact_max}"]}}"#);
    let wants = parse_wants(&doc_exact)?;
    assert_eq!(wants.subscribe.len(), 1);

    let with_ctrl = parse_wants(r#"{"subscribe":["spec\twith\nctrl"]}"#)?;
    assert_eq!(with_ctrl.subscribe.len(), 1);
    Ok(())
}

#[test]
fn request_entries_enforce_object_id_cap_bounds_uniqueness_and_ctrl_asymmetry() -> Result<()> {
    expect_parse_err(r#"{"requests":["not-obj"]}"#, "a request must be an object")?;
    expect_parse_err(
        r#"{"requests":[{"cap":"chat.say"}]}"#,
        "a request needs a string id",
    )?;
    expect_parse_err(
        r#"{"requests":[{"id":1,"cap":"chat.say"}]}"#,
        "a request needs a string id",
    )?;
    expect_parse_err(
        r#"{"requests":[{"id":"r0"}]}"#,
        "a request needs a string cap",
    )?;
    expect_parse_err(
        r#"{"requests":[{"id":"r0","cap":true}]}"#,
        "a request needs a string cap",
    )?;

    expect_parse_err(
        r#"{"requests":[{"id":"","cap":"chat.say"}]}"#,
        "request id must be 1 to",
    )?;
    expect_parse_err(
        r#"{"requests":[{"id":"bad\nid","cap":"chat.say"}]}"#,
        "without control characters",
    )?;
    expect_parse_err(
        r#"{"requests":[{"id":"r0","cap":""}]}"#,
        "request cap must be 1 to",
    )?;

    let long_id = "i".repeat(MAX_NAME_BYTES + 1);
    expect_parse_err(
        &format!(r#"{{"requests":[{{"id":"{long_id}","cap":"chat.say"}}]}}"#),
        "request id must be 1 to",
    )?;
    let long_cap = "c".repeat(MAX_NAME_BYTES + 1);
    expect_parse_err(
        &format!(r#"{{"requests":[{{"id":"r0","cap":"{long_cap}"}}]}}"#),
        "request cap must be 1 to",
    )?;

    expect_parse_err(
        r#"{"requests":[{"id":"dup","cap":"chat.say"},{"id":"dup","cap":"chat.say"}]}"#,
        "duplicate request id",
    )?;

    let cap_with_ctrl = parse_wants(r#"{"requests":[{"id":"r0","cap":"cap\tctrl"}]}"#)?;
    assert_eq!(cap_with_ctrl.requests.len(), 1);
    assert_eq!(cap_with_ctrl.requests[0].cap, "cap\tctrl");
    Ok(())
}

#[test]
fn request_args_bound_checks_compact_reserialized_bytes_not_raw_whitespace() -> Result<()> {
    let padding = " ".repeat(MAX_ARGS_BYTES + 64);
    let padded_doc = format!(
        r#"{{"requests":[{{"id":"r0","cap":"chat.say","args":{{{padding}"text":"ok"}}}}]}}"#
    );
    let parsed = parse_wants(&padded_doc)?;
    assert_eq!(parsed.requests.len(), 1);

    let oversize_payload = "x".repeat(MAX_ARGS_BYTES);
    let oversize_doc = format!(
        r#"{{"requests":[{{"id":"r0","cap":"chat.say","args":{{"text":"{oversize_payload}"}}}}]}}"#
    );
    expect_parse_err(&oversize_doc, "request args exceed")?;
    Ok(())
}
