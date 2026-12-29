//! Contract tests for `WANTS_PROTOCOL.md` §1 (`## 1. Document Schema`).
//!
//! Locks subtle §1 parse-time invariants in `id_caps::world_caps::parse_wants`:
//! - Unicode control characters (`char::is_control`) rejected in `request.id`
//!   yet permitted in `subscribe` specs and `request.cap` (byte-length-only).
//! - Multi-byte UTF-8 byte-length bounds (`MAX_NAME_BYTES = 64`) vs char count.
//! - Independent `MAX_WANTS_ENTRIES` caps on raw `subscribe` (pre-dedup) and
//!   `requests` within the same document.
//! - Exact diagnostic type labels for non-object `args` values and compact
//!   re-serialized `MAX_ARGS_BYTES` budgeting vs raw whitespace.
//! - `time.tick:` / `loc.watch:` overflow, leading-zero/`+` canonicalization,
//!   and unknown-spec fallback without consuming `MAX_LOC_WATCHES` /
//!   `MAX_TICK_INTERVALS` slots.
//! - Duplicate-key rejection anywhere in the document (including nested `args`
//!   and ignored unknown top-level keys).

use id_caps::world_caps::{
    MAX_ARGS_BYTES, MAX_LOC_WATCHES, MAX_NAME_BYTES, MAX_TICK_INTERVALS, MAX_WANTS_BYTES,
    MAX_WANTS_ENTRIES, MIN_LOC_WATCH_INTERVAL_MS, Subscription, parse_wants,
};
use serde_json::json;

#[test]
fn unicode_control_chars_rejected_only_in_request_id_and_utf8_byte_bounds_apply() {
    // Unicode C1 control U+0085 (NEL), ASCII DEL U+007F, and NUL U+0000 are
    // rejected in `request.id` by `char::is_control`.
    for bad_id in ["id\u{0085}nel", "id\u{007f}del", "id\u{0000}nul"] {
        let doc = json!({
            "v": 1,
            "requests": [{"id": bad_id, "cap": "chat.say"}]
        })
        .to_string();
        assert!(parse_wants(&doc).is_err());
    }

    // `subscribe` specs and `request.cap` enforce byte length only (control
    // characters are not rejected at parse time).
    let ctrl_doc = json!({
        "v": 1,
        "subscribe": ["sub\twith\u{0085}ctrl"],
        "requests": [{"id": "ok-id", "cap": "cap\nwith\u{007f}ctrl"}]
    })
    .to_string();
    let parsed = parse_wants(&ctrl_doc);
    assert!(parsed.is_ok());
    if let Ok(wants) = parsed {
        assert!(
            wants
                .subscribe
                .contains(&Subscription::Unknown("sub\twith\u{0085}ctrl".to_owned()))
        );
        assert_eq!(wants.requests.len(), 1);
        assert_eq!(wants.requests[0].cap, "cap\nwith\u{007f}ctrl");
        assert!(wants.caps().contains("sub\twith\u{0085}ctrl"));
        assert!(wants.caps().contains("cap\nwith\u{007f}ctrl"));
    }

    // Multi-byte UTF-8: 16 four-byte emoji = 64 bytes (MAX_NAME_BYTES) passes,
    // while 16 four-byte emoji + 1 ASCII byte = 65 bytes fails.
    let exact_64 = "🦀".repeat(MAX_NAME_BYTES / 4);
    assert_eq!(exact_64.len(), MAX_NAME_BYTES);
    let over_65 = format!("{exact_64}a");
    assert_eq!(over_65.len(), MAX_NAME_BYTES + 1);

    let ok_utf8 = json!({
        "subscribe": [exact_64],
        "requests": [{"id": exact_64, "cap": exact_64}]
    })
    .to_string();
    assert!(parse_wants(&ok_utf8).is_ok());

    let bad_utf8_id = json!({
        "requests": [{"id": over_65, "cap": "chat.say"}]
    })
    .to_string();
    assert!(parse_wants(&bad_utf8_id).is_err());

    let bad_utf8_sub = json!({
        "subscribe": [over_65]
    })
    .to_string();
    assert!(parse_wants(&bad_utf8_sub).is_err());
}

#[test]
fn subscribe_and_requests_entry_caps_are_independent_and_raw_pre_dedup() {
    let subs_64: Vec<&str> = vec!["players"; MAX_WANTS_ENTRIES];
    let reqs_64: Vec<serde_json::Value> = (0..MAX_WANTS_ENTRIES)
        .map(|i| json!({"id": format!("r{i}"), "cap": "chat.say"}))
        .collect();
    let max_doc = json!({
        "v": 1,
        "subscribe": subs_64,
        "requests": reqs_64
    })
    .to_string();
    let parsed = parse_wants(&max_doc);
    assert!(parsed.is_ok());
    if let Ok(wants) = parsed {
        assert_eq!(wants.subscribe.len(), 1);
        assert!(wants.subscribe.contains(&Subscription::Players));
        assert_eq!(wants.requests.len(), MAX_WANTS_ENTRIES);
        assert_eq!(wants.requests[0].id, "r0");
        assert_eq!(wants.requests[MAX_WANTS_ENTRIES - 1].id, "r63");
    }

    // 65 identical `"players"` entries still fail because raw array length is
    // checked before deduplication.
    let subs_65: Vec<&str> = vec!["players"; MAX_WANTS_ENTRIES + 1];
    let over_sub_doc = json!({"subscribe": subs_65}).to_string();
    assert!(parse_wants(&over_sub_doc).is_err());

    // 65 requests fails independently.
    let reqs_65: Vec<serde_json::Value> = (0..=MAX_WANTS_ENTRIES)
        .map(|i| json!({"id": format!("r{i}"), "cap": "chat.say"}))
        .collect();
    let over_req_doc = json!({"requests": reqs_65}).to_string();
    assert!(parse_wants(&over_req_doc).is_err());
}

#[test]
fn non_object_args_diagnostics_and_compact_args_budget_vs_raw_whitespace() {
    for (bad_args, expected_label) in [
        (json!(42), "a number"),
        (json!("hello"), "a string"),
        (json!([1, 2]), "an array"),
        (json!(true), "a boolean"),
    ] {
        let doc = json!({
            "requests": [{"id": "r0", "cap": "chat.say", "args": bad_args}]
        })
        .to_string();
        let err = parse_wants(&doc).err();
        assert!(err.is_some());
        if let Some(error) = err {
            let msg = format!("{error}");
            assert!(msg.contains(expected_label));
        }
    }

    // Raw whitespace inside `args` does not count against `MAX_ARGS_BYTES`,
    // only compact re-serialized `args` bytes do (while raw bytes still count
    // against `MAX_WANTS_BYTES`).
    let pad = " ".repeat(MAX_ARGS_BYTES + 128);
    let spaced_doc =
        format!(r#"{{"v":1,"requests":[{{"id":"r0","cap":"chat.say","args":{{{pad}"k":"v"}}}}]}}"#);
    assert!(spaced_doc.len() <= MAX_WANTS_BYTES);
    assert!(parse_wants(&spaced_doc).is_ok());

    // Compact `args` right at MAX_ARGS_BYTES passes; +1 byte fails.
    let overhead = r#"{"p":""}"#.len();
    let exact_args_doc = json!({
        "requests": [{"id": "r0", "cap": "chat.say", "args": {"p": "x".repeat(MAX_ARGS_BYTES - overhead)}}]
    })
    .to_string();
    assert!(parse_wants(&exact_args_doc).is_ok());

    let over_args_doc = json!({
        "requests": [{"id": "r0", "cap": "chat.say", "args": {"p": "x".repeat(MAX_ARGS_BYTES - overhead + 1)}}]
    })
    .to_string();
    assert!(parse_wants(&over_args_doc).is_err());
}

#[test]
fn tick_and_loc_watch_canonicalization_overflow_and_unknown_fallback_slots() {
    // Leading zeros, leading `+`, and bare `loc.watch` canonicalize and
    // deduplicate before MAX_TICK_INTERVALS / MAX_LOC_WATCHES are checked.
    // Malformed / overflow / sub-floor specs become `Subscription::Unknown`
    // and do NOT consume tick or loc.watch budget slots.
    let doc = json!({
        "subscribe": [
            "time.tick:100",
            "time.tick:00100",
            "time.tick:+100",
            "time.tick:200",
            "time.tick:300",
            "time.tick:400",
            "time.tick:0",
            "time.tick:18446744073709551616",
            "loc.watch",
            "loc.watch:5000",
            "loc.watch:005000",
            "loc.watch:+5000",
            "loc.watch:6000",
            "loc.watch:7000",
            "loc.watch:8000",
            "loc.watch:0",
            "loc.watch:4999",
            "loc.watch:18446744073709551616",
            "loc.watch.extra"
        ]
    })
    .to_string();
    let parsed = parse_wants(&doc);
    assert!(parsed.is_ok());
    if let Ok(wants) = parsed {
        let tick_count = wants
            .subscribe
            .iter()
            .filter(|sub| matches!(sub, Subscription::Tick(_)))
            .count();
        let loc_count = wants
            .subscribe
            .iter()
            .filter(|sub| matches!(sub, Subscription::LocWatch(_)))
            .count();
        assert_eq!(tick_count, MAX_TICK_INTERVALS);
        assert_eq!(loc_count, MAX_LOC_WATCHES);
        assert!(
            wants
                .subscribe
                .contains(&Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS))
        );
        assert_eq!(
            Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS).spec(),
            "loc.watch:5000"
        );
        assert!(
            wants
                .subscribe
                .contains(&Subscription::Unknown("time.tick:0".to_owned()))
        );
        assert!(wants.subscribe.contains(&Subscription::Unknown(
            "time.tick:18446744073709551616".to_owned()
        )));
        assert!(
            wants
                .subscribe
                .contains(&Subscription::Unknown("loc.watch:4999".to_owned()))
        );
        assert!(
            wants
                .subscribe
                .contains(&Subscription::Unknown("loc.watch.extra".to_owned()))
        );
    }
}

#[test]
fn unknown_keys_ignored_but_duplicate_keys_anywhere_rejected() {
    let with_unknowns = json!({
        "v": 1,
        "extra_top": {"ignored": true},
        "requests": [{"id": "r0", "cap": "chat.say", "extra_req": [1, 2, 3]}]
    })
    .to_string();
    let parsed = parse_wants(&with_unknowns);
    assert!(parsed.is_ok());
    if let Ok(wants) = parsed {
        assert_eq!(wants.requests.len(), 1);
        assert_eq!(wants.requests[0].args, serde_json::Value::Null);
    }

    // Duplicate keys inside nested `args` or even inside an ignored top-level
    // key are rejected by `parse_json_without_duplicate_keys`.
    let dup_nested_args =
        r#"{"v":1,"requests":[{"id":"r0","cap":"chat.say","args":{"a":1,"a":2}}]}"#;
    assert!(parse_wants(dup_nested_args).is_err());

    let dup_ignored_top = r#"{"v":1,"extra":1,"extra":2}"#;
    assert!(parse_wants(dup_ignored_top).is_err());

    // Float version `1.0` and `null` version are rejected.
    assert!(parse_wants(r#"{"v":1.0}"#).is_err());
    assert!(parse_wants(r#"{"v":null}"#).is_err());
}
