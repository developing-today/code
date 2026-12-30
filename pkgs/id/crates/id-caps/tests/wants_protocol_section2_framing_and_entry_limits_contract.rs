//! Contract tests locking Section 2.1 (`Document, Subscription, and Event
//! Framing Limits`, lines 88-109) of `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`
//! against `id_caps::world_caps::parse_wants`:
//! - `WANTS_VERSION` (`1`) optional version check
//! - `MAX_WANTS_BYTES` (`65536`) exact document byte boundary
//! - `MAX_WANTS_ENTRIES` (`64`) cap for both `subscribe` and `requests`
//! - `MAX_NAME_BYTES` (`64`) cap for subscription specs, request `id`, and `cap`
//! - `MAX_ARGS_BYTES` (`8192`) cap for serialized request `args`
//! - `MAX_EVENT_BYTES` (`65536`) and `MAX_PENDING_FORMS` (`64`).

use id_caps::world_caps::{
    MAX_ARGS_BYTES, MAX_EVENT_BYTES, MAX_NAME_BYTES, MAX_PENDING_FORMS, MAX_WANTS_BYTES,
    MAX_WANTS_ENTRIES, WANTS_VERSION, parse_wants,
};

#[test]
fn section2_version_and_document_byte_cap_are_enforced() {
    assert_eq!(WANTS_VERSION, 1);
    assert_eq!(MAX_WANTS_BYTES, 65_536);
    assert_eq!(MAX_EVENT_BYTES, 65_536);
    assert_eq!(MAX_PENDING_FORMS, 64);

    assert!(parse_wants("{}").is_ok());
    assert!(parse_wants(r#"{"v":1}"#).is_ok());
    assert!(parse_wants(r#"{"v":0}"#).is_err());
    assert!(parse_wants(r#"{"v":2}"#).is_err());

    let prefix = r#"{"v":1}"#;
    let at_cap = format!("{prefix}{}", " ".repeat(MAX_WANTS_BYTES - prefix.len()));
    assert_eq!(at_cap.len(), MAX_WANTS_BYTES);
    assert!(
        parse_wants(&at_cap).is_ok(),
        "document of exactly MAX_WANTS_BYTES must parse"
    );

    let over_cap = format!("{at_cap} ");
    assert_eq!(over_cap.len(), MAX_WANTS_BYTES + 1);
    assert!(
        parse_wants(&over_cap).is_err(),
        "document exceeding MAX_WANTS_BYTES must be rejected"
    );
}

#[test]
fn section2_subscribe_and_requests_entry_caps_are_enforced() {
    assert_eq!(MAX_WANTS_ENTRIES, 64);

    let subs_at_cap: Vec<String> = (0..MAX_WANTS_ENTRIES)
        .map(|i| format!(r#""sub.{i}""#))
        .collect();
    let subs_ok = format!(r#"{{"subscribe":[{}]}}"#, subs_at_cap.join(","));
    assert!(parse_wants(&subs_ok).is_ok());

    let subs_over_cap: Vec<String> = (0..=MAX_WANTS_ENTRIES)
        .map(|i| format!(r#""sub.{i}""#))
        .collect();
    let subs_err = format!(r#"{{"subscribe":[{}]}}"#, subs_over_cap.join(","));
    assert!(parse_wants(&subs_err).is_err());

    let reqs_at_cap: Vec<String> = (0..MAX_WANTS_ENTRIES)
        .map(|i| format!(r#"{{"id":"r{i}","cap":"time.now"}}"#))
        .collect();
    let reqs_ok = format!(r#"{{"requests":[{}]}}"#, reqs_at_cap.join(","));
    assert!(parse_wants(&reqs_ok).is_ok());

    let reqs_over_cap: Vec<String> = (0..=MAX_WANTS_ENTRIES)
        .map(|i| format!(r#"{{"id":"r{i}","cap":"time.now"}}"#))
        .collect();
    let reqs_err = format!(r#"{{"requests":[{}]}}"#, reqs_over_cap.join(","));
    assert!(parse_wants(&reqs_err).is_err());
}

#[test]
fn section2_name_and_args_byte_caps_are_enforced() {
    assert_eq!(MAX_NAME_BYTES, 64);
    assert_eq!(MAX_ARGS_BYTES, 8_192);

    let name_ok = "a".repeat(MAX_NAME_BYTES);
    let name_over = "a".repeat(MAX_NAME_BYTES + 1);

    assert!(parse_wants(&format!(r#"{{"subscribe":["{name_ok}"]}}"#)).is_ok());
    assert!(parse_wants(&format!(r#"{{"subscribe":["{name_over}"]}}"#)).is_err());
    assert!(parse_wants(r#"{"subscribe":[""]}"#).is_err());

    assert!(
        parse_wants(&format!(
            r#"{{"requests":[{{"id":"{name_ok}","cap":"{name_ok}"}}]}}"#
        ))
        .is_ok()
    );
    assert!(
        parse_wants(&format!(
            r#"{{"requests":[{{"id":"{name_over}","cap":"time.now"}}]}}"#
        ))
        .is_err()
    );
    assert!(
        parse_wants(&format!(
            r#"{{"requests":[{{"id":"r1","cap":"{name_over}"}}]}}"#
        ))
        .is_err()
    );

    // Compact JSON for `{"k":"..."}` is 8 bytes + payload length.
    let payload_at_cap = "x".repeat(MAX_ARGS_BYTES - 8);
    let args_ok = format!(
        r#"{{"requests":[{{"id":"r1","cap":"kv.set","args":{{"k":"{payload_at_cap}"}}}}]}}"#
    );
    assert!(parse_wants(&args_ok).is_ok());

    let payload_over = "x".repeat(MAX_ARGS_BYTES - 7);
    let args_err = format!(
        r#"{{"requests":[{{"id":"r1","cap":"kv.set","args":{{"k":"{payload_over}"}}}}]}}"#
    );
    assert!(parse_wants(&args_err).is_err());
}
