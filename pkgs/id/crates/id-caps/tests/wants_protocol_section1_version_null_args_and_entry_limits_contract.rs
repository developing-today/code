//! Contract tests for `WANTS_PROTOCOL.md` Section 1 (`## 1. Document Schema (parse_wants)`):
//! `v` version validation, independent `MAX_WANTS_ENTRIES` limits (raw pre-dedup for
//! `subscribe`), `request.args` type rejection matrix, `request.id` vs `cap`/`subscribe`
//! control-char and UTF-8 byte-length asymmetry, and exact `MAX_WANTS_BYTES` limit.

use id_caps::world_caps::{
    MAX_NAME_BYTES, MAX_WANTS_BYTES, MAX_WANTS_ENTRIES, WANTS_VERSION, parse_wants,
};

#[test]
fn wants_version_accepts_only_unsigned_integer_one_or_omitted() {
    assert_eq!(WANTS_VERSION, 1);
    assert!(parse_wants("{}").is_ok());
    assert!(parse_wants(r#"{"v":1}"#).is_ok());

    for bad in [
        r#"{"v":0}"#,
        r#"{"v":2}"#,
        r#"{"v":1.0}"#,
        r#"{"v":null}"#,
        r#"{"v":"1"}"#,
        r#"{"v":true}"#,
        r#"{"v":-1}"#,
    ] {
        assert!(parse_wants(bad).is_err(), "expected rejection for {bad}");
    }
}

#[test]
fn subscribe_and_requests_enforce_independent_raw_entry_limits_and_non_null_arrays() {
    assert_eq!(MAX_WANTS_ENTRIES, 64);
    assert!(parse_wants(r#"{"subscribe":null}"#).is_err());
    assert!(parse_wants(r#"{"requests":null}"#).is_err());
    assert!(parse_wants(r#"{"subscribe":{}}"#).is_err());
    assert!(parse_wants(r#"{"requests":{}}"#).is_err());

    let subs_64: Vec<String> = (0..MAX_WANTS_ENTRIES)
        .map(|i| format!(r#""sub.{i}""#))
        .collect();
    let reqs_64: Vec<String> = (0..MAX_WANTS_ENTRIES)
        .map(|i| format!(r#"{{"id":"r{i}","cap":"time.now"}}"#))
        .collect();
    let both_at_limit = format!(
        r#"{{"subscribe":[{}],"requests":[{}]}}"#,
        subs_64.join(","),
        reqs_64.join(",")
    );
    let parsed = parse_wants(&both_at_limit);
    assert!(parsed.is_ok());
    if let Ok(wants) = parsed {
        assert_eq!(wants.subscribe.len(), MAX_WANTS_ENTRIES);
        assert_eq!(wants.requests.len(), MAX_WANTS_ENTRIES);
    }

    // Raw subscribe length is enforced BEFORE deduplication.
    let dup_65_subs: Vec<&str> = vec![r#""players""#; MAX_WANTS_ENTRIES + 1];
    let over_subs = format!(r#"{{"subscribe":[{}]}}"#, dup_65_subs.join(","));
    assert!(parse_wants(&over_subs).is_err());

    let reqs_65: Vec<String> = (0..=MAX_WANTS_ENTRIES)
        .map(|i| format!(r#"{{"id":"r{i}","cap":"time.now"}}"#))
        .collect();
    let over_reqs = format!(r#"{{"requests":[{}]}}"#, reqs_65.join(","));
    assert!(parse_wants(&over_reqs).is_err());
}

#[test]
fn request_args_accepts_only_omitted_null_or_object() {
    let ok_cases = [
        r#"{"requests":[{"id":"r1","cap":"time.now"}]}"#,
        r#"{"requests":[{"id":"r1","cap":"time.now","args":null}]}"#,
        r#"{"requests":[{"id":"r1","cap":"time.now","args":{}}]}"#,
    ];
    for doc in ok_cases {
        assert!(parse_wants(doc).is_ok(), "expected ok for {doc}");
    }

    let bad_cases = [
        r#"{"requests":[{"id":"r1","cap":"time.now","args":42}]}"#,
        r#"{"requests":[{"id":"r1","cap":"time.now","args":"str"}]}"#,
        r#"{"requests":[{"id":"r1","cap":"time.now","args":[]}]}"#,
        r#"{"requests":[{"id":"r1","cap":"time.now","args":true}]}"#,
        r#"{"requests":[{"id":"r1","cap":"time.now","args":false}]}"#,
    ];
    for doc in bad_cases {
        assert!(parse_wants(doc).is_err(), "expected err for {doc}");
    }
}

#[test]
fn request_id_control_char_and_utf8_byte_length_asymmetry_and_doc_size_boundary() {
    assert_eq!(MAX_NAME_BYTES, 64);
    assert_eq!(MAX_WANTS_BYTES, 65_536);

    // request.id forbids control characters and duplicates.
    assert!(parse_wants(r#"{"requests":[{"id":"r\t1","cap":"time.now"}]}"#).is_err());
    assert!(parse_wants(r#"{"requests":[{"id":"r\n1","cap":"time.now"}]}"#).is_err());
    assert!(parse_wants(r#"{"requests":[{"id":"","cap":"time.now"}]}"#).is_err());
    assert!(
        parse_wants(r#"{"requests":[{"id":"dup","cap":"time.now"},{"id":"dup","cap":"kv.get"}]}"#)
            .is_err()
    );

    // request.cap and subscribe specs allow control characters at parse time and enforce byte length.
    assert!(
        parse_wants(r#"{"subscribe":["spec\tctrl"],"requests":[{"id":"r1","cap":"cap\tctrl"}]}"#)
            .is_ok()
    );

    // 32 two-byte UTF-8 chars ("é") = 64 bytes (ok); +1 ASCII byte = 65 bytes (err).
    let utf8_64 = "é".repeat(32);
    assert_eq!(utf8_64.len(), MAX_NAME_BYTES);
    let ok_utf8 =
        format!(r#"{{"subscribe":["{utf8_64}"],"requests":[{{"id":"r1","cap":"{utf8_64}"}}]}}"#);
    assert!(parse_wants(&ok_utf8).is_ok());

    let over_utf8 = format!(r#"{{"subscribe":["{utf8_64}x"]}}"#);
    assert!(parse_wants(&over_utf8).is_err());

    // Exact MAX_WANTS_BYTES boundary.
    let at_doc_limit = format!("{{{}}}", " ".repeat(MAX_WANTS_BYTES - 2));
    assert_eq!(at_doc_limit.len(), MAX_WANTS_BYTES);
    assert!(parse_wants(&at_doc_limit).is_ok());

    let over_doc_limit = format!("{{{}}}", " ".repeat(MAX_WANTS_BYTES - 1));
    assert_eq!(over_doc_limit.len(), MAX_WANTS_BYTES + 1);
    assert!(parse_wants(&over_doc_limit).is_err());
}
