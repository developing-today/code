//! Contract tests for `WANTS_PROTOCOL.md` Section 2.1 (core document,
//! subscription, and event framing limit constants and live `parse_wants`
//! boundary enforcement).

use anyhow::Result;
use id_caps::world_caps::{
    MAX_ARGS_BYTES, MAX_EVENT_BYTES, MAX_NAME_BYTES, MAX_WANTS_BYTES, MAX_WANTS_ENTRIES,
    WANTS_VERSION, parse_wants,
};

#[test]
fn section2_1_core_framing_limit_constants_match_specification() {
    assert_eq!(WANTS_VERSION, 1);
    assert_eq!(MAX_WANTS_BYTES, 65_536);
    assert_eq!(MAX_WANTS_ENTRIES, 64);
    assert_eq!(MAX_NAME_BYTES, 64);
    assert_eq!(MAX_ARGS_BYTES, 8_192);
    assert_eq!(MAX_EVENT_BYTES, 65_536);
}

#[test]
fn parse_wants_enforces_version_document_size_name_length_and_args_size_bounds() -> Result<()> {
    let minimal = parse_wants(r#"{"v":1,"subscribe":[],"requests":[]}"#)?;
    assert!(minimal.subscribe.is_empty());
    assert!(minimal.requests.is_empty());

    assert!(parse_wants(r#"{"v":2,"requests":[]}"#).is_err());

    let oversized_doc = format!("{}{}", " ".repeat(MAX_WANTS_BYTES), "{}");
    assert!(oversized_doc.len() > MAX_WANTS_BYTES);
    assert!(parse_wants(&oversized_doc).is_err());

    let max_id = "a".repeat(MAX_NAME_BYTES);
    let ok_id_doc = format!(r#"{{"requests":[{{"id":"{max_id}","cap":"time.now"}}]}}"#);
    assert!(parse_wants(&ok_id_doc).is_ok());

    let over_id = "a".repeat(MAX_NAME_BYTES + 1);
    let bad_id_doc = format!(r#"{{"requests":[{{"id":"{over_id}","cap":"time.now"}}]}}"#);
    assert!(parse_wants(&bad_id_doc).is_err());

    let over_args_val = "x".repeat(MAX_ARGS_BYTES);
    let bad_args_doc = format!(
        r#"{{"requests":[{{"id":"r1","cap":"kv.set","args":{{"v":"{over_args_val}"}}}}]}}"#
    );
    assert!(parse_wants(&bad_args_doc).is_err());

    let scalar_args_doc = r#"{"requests":[{"id":"r1","cap":"time.now","args":42}]}"#;
    assert!(parse_wants(scalar_args_doc).is_err());

    Ok(())
}
