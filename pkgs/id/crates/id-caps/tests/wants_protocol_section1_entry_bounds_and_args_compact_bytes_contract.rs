//! Contract tests for `WANTS_PROTOCOL.md` Section 1 (lines 28-85):
//! exact boundary enforcement for `MAX_WANTS_BYTES`, raw-array `MAX_WANTS_ENTRIES`
//! independence, `MAX_NAME_BYTES`, and compact re-serialized `MAX_ARGS_BYTES`.

use id_caps::world_caps::{
    MAX_ARGS_BYTES, MAX_NAME_BYTES, MAX_WANTS_BYTES, MAX_WANTS_ENTRIES, parse_wants,
};

#[test]
fn section1_max_wants_bytes_exact_boundary() {
    assert_eq!(MAX_WANTS_BYTES, 65_536);

    // Exact MAX_WANTS_BYTES JSON object with whitespace padding succeeds.
    let exact = format!("{{}}{}", " ".repeat(MAX_WANTS_BYTES - 2));
    assert_eq!(exact.len(), MAX_WANTS_BYTES);
    assert!(parse_wants(&exact).is_ok());

    // One byte over MAX_WANTS_BYTES fails before JSON parsing.
    let over = format!("{{}}{}", " ".repeat(MAX_WANTS_BYTES - 1));
    assert_eq!(over.len(), MAX_WANTS_BYTES + 1);
    assert!(parse_wants(&over).is_err());
}

#[test]
fn section1_max_wants_entries_independent_and_enforced_before_subscribe_dedup() {
    assert_eq!(MAX_WANTS_ENTRIES, 64);

    // 64 duplicate subscribe entries + 64 distinct requests succeed independently.
    let subs_64 = vec![r#""players""#; MAX_WANTS_ENTRIES].join(",");
    let reqs_64: Vec<String> = (0..MAX_WANTS_ENTRIES)
        .map(|i| format!(r#"{{"id":"r{i}","cap":"time.now"}}"#))
        .collect();
    let both_at_limit = format!(
        r#"{{"v":1,"subscribe":[{subs_64}],"requests":[{}]}}"#,
        reqs_64.join(",")
    );
    let parsed = parse_wants(&both_at_limit);
    assert!(parsed.is_ok());
    if let Ok(wants) = parsed {
        assert_eq!(wants.subscribe.len(), 1);
        assert_eq!(wants.requests.len(), MAX_WANTS_ENTRIES);
    }

    // 65 raw subscribe entries fail even though all 65 are identical ("players").
    let subs_65 = vec![r#""players""#; MAX_WANTS_ENTRIES + 1].join(",");
    let too_many_subs = format!(r#"{{"subscribe":[{subs_65}]}}"#);
    assert!(parse_wants(&too_many_subs).is_err());

    // 65 requests fail.
    let reqs_65: Vec<String> = (0..=MAX_WANTS_ENTRIES)
        .map(|i| format!(r#"{{"id":"r{i}","cap":"time.now"}}"#))
        .collect();
    let too_many_reqs = format!(r#"{{"requests":[{}]}}"#, reqs_65.join(","));
    assert!(parse_wants(&too_many_reqs).is_err());
}

#[test]
fn section1_max_name_bytes_exact_boundaries_for_subscribe_id_and_cap() {
    assert_eq!(MAX_NAME_BYTES, 64);

    let name_64 = "a".repeat(MAX_NAME_BYTES);
    let name_65 = "a".repeat(MAX_NAME_BYTES + 1);

    // 1 byte and 64 bytes succeed for subscribe spec, request id, and request cap.
    let ok_doc = format!(
        r#"{{"subscribe":["s","{name_64}"],"requests":[{{"id":"i","cap":"c"}},{{"id":"{name_64}","cap":"{name_64}"}}]}}"#
    );
    assert!(parse_wants(&ok_doc).is_ok());

    // Empty or 65-byte strings fail for each field.
    for invalid in [
        r#"{"subscribe":[""]}"#.to_owned(),
        format!(r#"{{"subscribe":["{name_65}"]}}"#),
        r#"{"requests":[{"id":"","cap":"time.now"}]}"#.to_owned(),
        format!(r#"{{"requests":[{{"id":"{name_65}","cap":"time.now"}}]}}"#),
        r#"{"requests":[{"id":"r0","cap":""}]}"#.to_owned(),
        format!(r#"{{"requests":[{{"id":"r0","cap":"{name_65}"}}]}}"#),
    ] {
        assert!(parse_wants(&invalid).is_err());
    }
}

#[test]
fn section1_max_args_bytes_measured_on_compact_reserialized_json() {
    assert_eq!(MAX_ARGS_BYTES, 8 * 1024);

    // Compact JSON for {"p":"<val>"} has 8 bytes of overhead: {"p":""}
    let exact_val = "x".repeat(MAX_ARGS_BYTES - 8);
    // Add generous raw whitespace inside args so raw length > MAX_ARGS_BYTES,
    // while compact length == MAX_ARGS_BYTES.
    let pad = " ".repeat(256);
    let ok_with_ws = format!(
        r#"{{"requests":[{{"id":"r0","cap":"kv.set","args":{{{pad}"p":{pad}"{exact_val}"{pad}}}}}]}}"#
    );
    assert!(parse_wants(&ok_with_ws).is_ok());

    // One byte over MAX_ARGS_BYTES in compact form fails.
    let over_val = "x".repeat(MAX_ARGS_BYTES - 7);
    let over_compact = format!(
        r#"{{"requests":[{{"id":"r0","cap":"kv.set","args":{{"p":"{over_val}"}}}}]}}"#
    );
    assert!(parse_wants(&over_compact).is_err());
}
