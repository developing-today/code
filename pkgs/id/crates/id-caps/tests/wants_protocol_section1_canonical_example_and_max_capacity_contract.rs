//! Contract tests pinning `WANTS_PROTOCOL.md` §1 canonical example document,
//! combined max-capacity `subscribe` + `requests` envelope, multi-byte UTF-8
//! `MAX_NAME_BYTES` / `MAX_WANTS_BYTES` exact ceilings, and `parse_wants`
//! diagnostic error strings.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    MAX_LOC_WATCHES, MAX_NAME_BYTES, MAX_TICK_INTERVALS, MAX_WANTS_BYTES, MAX_WANTS_ENTRIES,
    Request, Subscription, Wants, parse_wants,
};
use serde_json::json;

#[test]
fn section1_canonical_example_document_matches_parsed_wants_and_ignores_extra_keys()
-> Result<(), String> {
    let canonical = r#"{
  "v": 1,
  "subscribe": ["time.tick:1000", "players"],
  "requests": [{ "id": "r0", "cap": "chat.say", "args": { "text": "hello" } }]
}"#;

    let parsed = parse_wants(canonical).map_err(|err| format!("canonical doc failed: {err}"))?;
    let expected = Wants {
        subscribe: BTreeSet::from([Subscription::Players, Subscription::Tick(1_000)]),
        requests: vec![Request {
            id: String::from("r0"),
            cap: String::from("chat.say"),
            args: json!({ "text": "hello" }),
        }],
    };
    assert_eq!(parsed, expected);
    assert_eq!(
        parsed.caps(),
        BTreeSet::from([
            String::from("chat.say"),
            String::from("players"),
            String::from("time.tick"),
        ])
    );

    let with_unknown_keys = r#"{
  "v": 1,
  "extra_top": { "nested": [1, 2, 3] },
  "subscribe": ["time.tick:1000", "players"],
  "requests": [{ "id": "r0", "cap": "chat.say", "args": { "text": "hello" }, "extra_req": true }]
}"#;
    let parsed_with_extra = parse_wants(with_unknown_keys)
        .map_err(|err| format!("canonical doc with extra keys failed: {err}"))?;
    assert_eq!(parsed_with_extra, expected);

    Ok(())
}

#[test]
fn section1_combined_max_capacity_document_succeeds_and_preserves_request_order()
-> Result<(), String> {
    let mut subscribe = Vec::with_capacity(MAX_WANTS_ENTRIES);
    for tick_idx in 1..=MAX_TICK_INTERVALS {
        subscribe.push(format!("time.tick:{}", tick_idx * 250));
    }
    for loc_idx in 0..MAX_LOC_WATCHES {
        subscribe.push(format!("loc.watch:{}", 5_000 + loc_idx * 1_000));
    }
    subscribe.push(String::from("players"));
    while subscribe.len() < MAX_WANTS_ENTRIES {
        subscribe.push(format!("custom.sub.{}", subscribe.len()));
    }
    assert_eq!(subscribe.len(), MAX_WANTS_ENTRIES);

    let mut requests = Vec::with_capacity(MAX_WANTS_ENTRIES);
    for idx in 0..MAX_WANTS_ENTRIES {
        requests.push(json!({
            "id": format!("req-{idx:02}"),
            "cap": "time.now",
            "args": null
        }));
    }

    let doc = json!({
        "v": 1,
        "subscribe": subscribe,
        "requests": requests,
    });
    let raw = serde_json::to_string(&doc).map_err(|err| format!("serialize failed: {err}"))?;
    assert!(raw.len() <= MAX_WANTS_BYTES);

    let parsed = parse_wants(&raw).map_err(|err| format!("max-capacity doc failed: {err}"))?;
    assert_eq!(parsed.subscribe.len(), MAX_WANTS_ENTRIES);
    assert_eq!(parsed.requests.len(), MAX_WANTS_ENTRIES);

    for (idx, req) in parsed.requests.iter().enumerate() {
        assert_eq!(req.id, format!("req-{idx:02}"));
        assert_eq!(req.cap, "time.now");
        assert!(req.args.is_null());
    }

    let caps = parsed.caps();
    assert!(caps.contains("time.tick"));
    assert!(caps.contains("loc.watch"));
    assert!(caps.contains("players"));
    assert!(caps.contains("time.now"));
    // 4 ticks -> 1 cap, 4 loc watches -> 1 cap, 1 players, 1 time.now, plus 55 custom unknown specs.
    assert_eq!(caps.len(), 59);

    Ok(())
}

#[test]
fn section1_multibyte_utf8_name_and_document_byte_ceilings() -> Result<(), String> {
    // 16 four-byte UTF-8 characters == 64 bytes == MAX_NAME_BYTES.
    let exact_name = "🚀".repeat(16);
    assert_eq!(exact_name.len(), MAX_NAME_BYTES);
    let over_name = format!("a{exact_name}");
    assert_eq!(over_name.len(), MAX_NAME_BYTES + 1);

    let valid_doc = json!({
        "v": 1,
        "subscribe": [exact_name],
        "requests": [{ "id": exact_name, "cap": exact_name }]
    });
    let valid_raw =
        serde_json::to_string(&valid_doc).map_err(|err| format!("serialize failed: {err}"))?;
    let parsed = parse_wants(&valid_raw).map_err(|err| format!("64-byte UTF-8 failed: {err}"))?;
    assert_eq!(parsed.subscribe.len(), 1);
    assert_eq!(parsed.requests.len(), 1);

    let over_sub = json!({ "subscribe": [over_name] });
    let over_sub_raw =
        serde_json::to_string(&over_sub).map_err(|err| format!("serialize failed: {err}"))?;
    assert!(parse_wants(&over_sub_raw).is_err());

    let over_id = json!({ "requests": [{ "id": over_name, "cap": "time.now" }] });
    let over_id_raw =
        serde_json::to_string(&over_id).map_err(|err| format!("serialize failed: {err}"))?;
    assert!(parse_wants(&over_id_raw).is_err());

    let over_cap = json!({ "requests": [{ "id": "r1", "cap": over_name }] });
    let over_cap_raw =
        serde_json::to_string(&over_cap).map_err(|err| format!("serialize failed: {err}"))?;
    assert!(parse_wants(&over_cap_raw).is_err());

    // Exact MAX_WANTS_BYTES (65,536 bytes) document with UTF-8 padding succeeds.
    let prefix = "{\"v\":1,\"pad\":\"";
    let suffix = "\"}";
    let remaining = MAX_WANTS_BYTES - prefix.len() - suffix.len();
    let pad = "a".repeat(remaining);
    let exact_doc = format!("{prefix}{pad}{suffix}");
    assert_eq!(exact_doc.len(), MAX_WANTS_BYTES);
    assert!(parse_wants(&exact_doc).is_ok());

    // MAX_WANTS_BYTES + 1 bytes fails with size error BEFORE JSON parsing, even on invalid JSON.
    let oversized_garbage = "!".repeat(MAX_WANTS_BYTES + 1);
    let err = parse_wants(&oversized_garbage);
    assert!(err.is_err());
    if let Err(report) = err {
        let msg = format!("{report}");
        assert!(
            msg.contains("exceeds 65536 bytes"),
            "unexpected error: {msg}"
        );
    }

    Ok(())
}

#[test]
fn section1_parse_wants_error_diagnostics_cover_all_schema_rejection_branches() {
    let cases = [
        ("{not json", "wants is not JSON"),
        ("[]", "wants must be a JSON object"),
        (r#"{"v":2}"#, "unsupported wants version"),
        (r#"{"subscribe":null}"#, "wants.subscribe must be an array"),
        (
            r#"{"subscribe":[1]}"#,
            "wants.subscribe entries must be strings",
        ),
        (
            r#"{"subscribe":[""]}"#,
            "subscription spec must be 1 to 64 bytes",
        ),
        (r#"{"requests":null}"#, "wants.requests must be an array"),
        (r#"{"requests":[1]}"#, "a request must be an object"),
        (
            r#"{"requests":[{"cap":"time.now"}]}"#,
            "a request needs a string id",
        ),
        (
            r#"{"requests":[{"id":"r0"}]}"#,
            "a request needs a string cap",
        ),
        (
            r#"{"requests":[{"id":"r0","cap":"time.now"},{"id":"r0","cap":"time.now"}]}"#,
            "duplicate request id",
        ),
        (
            r#"{"subscribe":["time.tick:1","time.tick:2","time.tick:3","time.tick:4","time.tick:5"]}"#,
            "at most 4 tick intervals",
        ),
        (
            r#"{"subscribe":["loc.watch:5000","loc.watch:6000","loc.watch:7000","loc.watch:8000","loc.watch:9000"]}"#,
            "at most 4 location watches",
        ),
    ];

    for (doc, expected_substring) in cases {
        let outcome = parse_wants(doc);
        assert!(outcome.is_err(), "expected error for `{doc}`");
        if let Err(err) = outcome {
            let msg = format!("{err}");
            assert!(
                msg.contains(expected_substring),
                "for `{doc}`, expected `{expected_substring}` in `{msg}`"
            );
        }
    }
}
