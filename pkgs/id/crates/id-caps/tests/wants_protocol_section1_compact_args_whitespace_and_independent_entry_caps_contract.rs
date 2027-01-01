//! Contract tests for `WANTS_PROTOCOL.md` Section 1 (`parse_wants`),
//! pinning compact `args` re-serialization vs raw whitespace
//! (`MAX_ARGS_BYTES` vs `MAX_WANTS_BYTES`), independent pre-deduplication
//! `MAX_WANTS_ENTRIES` budgets for `subscribe` and `requests`, unknown-key
//! ignoring and control-character asymmetry, and `time.tick` / `loc.watch`
//! canonicalization with post-deduplication interval caps.

use std::fmt::Write as _;

use anyhow::{Result, anyhow};
use id_caps::world_caps::{
    MAX_ARGS_BYTES, MAX_LOC_WATCHES, MAX_NAME_BYTES, MAX_TICK_INTERVALS, MAX_WANTS_BYTES,
    MAX_WANTS_ENTRIES, MIN_LOC_WATCH_INTERVAL_MS, Subscription, WANTS_VERSION,
    parse_loc_watch_interval_ms, parse_wants,
};
use serde_json::json;

fn expect_parse_err(doc: &str, expected_substring: &str) -> Result<()> {
    match parse_wants(doc) {
        Ok(_) => Err(anyhow!(
            "expected parse_wants to fail containing {expected_substring:?}"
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
fn compact_args_limit_ignores_raw_whitespace_while_document_limit_counts_it() -> Result<()> {
    // Raw args text exceeds MAX_ARGS_BYTES via whitespace, while compact
    // re-serialized args (`{"k":1}`) is 7 bytes and total document is <= MAX_WANTS_BYTES.
    let pad = " ".repeat(MAX_ARGS_BYTES + 256);
    let doc_with_padded_args = format!(
        r#"{{"v":{WANTS_VERSION},"requests":[{{"id":"r0","cap":"chat.say","args":{{{pad}"k":1{pad}}}}}]}}"#
    );
    assert!(doc_with_padded_args.len() <= MAX_WANTS_BYTES);
    let parsed = parse_wants(&doc_with_padded_args)?;
    assert_eq!(parsed.requests.len(), 1);
    assert_eq!(parsed.requests[0].args, json!({"k": 1}));

    // Exact compact MAX_ARGS_BYTES (`{"a":"..."}` has 8 bytes of framing).
    let exact_val_len = MAX_ARGS_BYTES - 8;
    let exact_val = "x".repeat(exact_val_len);
    let exact_args_doc = format!(
        r#"{{"v":{WANTS_VERSION},"requests":[{{"id":"r0","cap":"chat.say","args":{{"a":"{exact_val}"}}}}]}}"#
    );
    let parsed_exact = parse_wants(&exact_args_doc)?;
    assert_eq!(
        serde_json::to_vec(&parsed_exact.requests[0].args)?.len(),
        MAX_ARGS_BYTES
    );

    // Compact MAX_ARGS_BYTES + 1 must fail.
    let over_val = "x".repeat(exact_val_len + 1);
    let over_args_doc = format!(
        r#"{{"v":{WANTS_VERSION},"requests":[{{"id":"r0","cap":"chat.say","args":{{"a":"{over_val}"}}}}]}}"#
    );
    expect_parse_err(&over_args_doc, "request args exceed")?;

    // Document size check runs before JSON parsing: exact MAX_WANTS_BYTES passes,
    // while MAX_WANTS_BYTES + 1 fails with size error even on non-JSON input.
    let prefix = format!(r#"{{"v":{WANTS_VERSION}}}"#);
    let exact_doc_pad = " ".repeat(MAX_WANTS_BYTES - prefix.len());
    let exact_size_doc = format!("{prefix}{exact_doc_pad}");
    assert_eq!(exact_size_doc.len(), MAX_WANTS_BYTES);
    let _ = parse_wants(&exact_size_doc)?;

    let oversized_non_json = "{".repeat(MAX_WANTS_BYTES + 1);
    expect_parse_err(&oversized_non_json, "wants exceeds")?;
    Ok(())
}

#[test]
fn subscribe_and_requests_enforce_independent_pre_dedup_entry_caps() -> Result<()> {
    let mut sub_items = String::new();
    for idx in 0..MAX_WANTS_ENTRIES {
        if idx > 0 {
            sub_items.push(',');
        }
        sub_items.push_str(r#""players""#);
    }

    let mut req_items = String::new();
    for idx in 0..MAX_WANTS_ENTRIES {
        if idx > 0 {
            req_items.push(',');
        }
        write!(
            req_items,
            r#"{{"id":"req-{idx}","cap":"chat.say","args":null}}"#
        )?;
    }

    // Both arrays at MAX_WANTS_ENTRIES simultaneously succeed (budgets are independent).
    let combined =
        format!(r#"{{"v":{WANTS_VERSION},"subscribe":[{sub_items}],"requests":[{req_items}]}}"#);
    let parsed = parse_wants(&combined)?;
    assert_eq!(parsed.subscribe.len(), 1);
    assert!(parsed.subscribe.contains(&Subscription::Players));
    assert_eq!(parsed.requests.len(), MAX_WANTS_ENTRIES);
    assert_eq!(parsed.requests[0].id, "req-0");
    assert_eq!(
        parsed.requests[MAX_WANTS_ENTRIES - 1].id,
        format!("req-{}", MAX_WANTS_ENTRIES - 1)
    );

    // MAX_WANTS_ENTRIES + 1 duplicate subscribe entries still fail (enforced pre-dedup).
    let over_subs = format!(r#"{{"subscribe":[{sub_items},"players"]}}"#);
    expect_parse_err(&over_subs, "more than")?;

    // MAX_WANTS_ENTRIES + 1 requests fail.
    let over_reqs =
        format!(r#"{{"requests":[{req_items},{{"id":"req-extra","cap":"chat.say"}}]}}"#);
    expect_parse_err(&over_reqs, "more than")?;
    Ok(())
}

#[test]
fn unknown_keys_ignored_and_control_char_asymmetry_enforced() -> Result<()> {
    // Unknown top-level and per-request keys are silently ignored;
    // subscribe specs and request.cap allow control chars within MAX_NAME_BYTES.
    let doc = format!(
        r#"{{
            "v": {WANTS_VERSION},
            "ignored_top_key": [1, 2, 3],
            "subscribe": ["custom\u0007sub"],
            "requests": [
                {{
                    "id": "r0",
                    "cap": "custom\tcap",
                    "ignored_req_key": {{"nested": true}}
                }}
            ]
        }}"#
    );
    let parsed = parse_wants(&doc)?;
    assert!(
        parsed
            .subscribe
            .contains(&Subscription::Unknown(String::from("custom\u{0007}sub")))
    );
    assert_eq!(parsed.requests.len(), 1);
    assert_eq!(parsed.requests[0].cap, "custom\tcap");
    assert_eq!(parsed.requests[0].args, serde_json::Value::Null);

    // request.id rejects control characters (C0 and DEL).
    for bad_id in [r#"a\tb"#, r#"a\nb"#, r#"a\u0000b"#, r#"a\u007fb"#] {
        let bad_doc = format!(r#"{{"requests":[{{"id":"{bad_id}","cap":"chat.say"}}]}}"#);
        expect_parse_err(&bad_doc, "without control characters")?;
    }

    // Byte-length boundary MAX_NAME_BYTES applies to subscribe spec, request.id, and request.cap.
    let max_name = "a".repeat(MAX_NAME_BYTES);
    let ok_name_doc = format!(
        r#"{{"subscribe":["{max_name}"],"requests":[{{"id":"{max_name}","cap":"{max_name}"}}]}}"#
    );
    let parsed_max = parse_wants(&ok_name_doc)?;
    assert_eq!(parsed_max.requests[0].id.len(), MAX_NAME_BYTES);

    let over_name = "a".repeat(MAX_NAME_BYTES + 1);
    let bad_sub_len = format!(r#"{{"subscribe":["{over_name}"]}}"#);
    expect_parse_err(&bad_sub_len, "subscription spec must be")?;
    Ok(())
}

#[test]
fn tick_and_loc_watch_canonicalize_before_interval_cap_and_unknown_fallback() -> Result<()> {
    // Leading zeros and leading '+' canonicalize to the same Subscription and
    // deduplicate before MAX_TICK_INTERVALS / MAX_LOC_WATCHES are checked.
    let doc = format!(
        r#"{{
            "v": {WANTS_VERSION},
            "subscribe": [
                "time.tick:500",
                "time.tick:00500",
                "time.tick:+500",
                "time.tick:1000",
                "time.tick:2000",
                "time.tick:4000",
                "loc.watch",
                "loc.watch:{MIN_LOC_WATCH_INTERVAL_MS}",
                "loc.watch:0{MIN_LOC_WATCH_INTERVAL_MS}",
                "loc.watch:+{MIN_LOC_WATCH_INTERVAL_MS}",
                "loc.watch:10000",
                "loc.watch:15000",
                "loc.watch:20000",
                "time.tick:0",
                "time.tick:abc",
                "loc.watch:4999",
                "loc.watch:abc",
                "loc.watch.extra"
            ]
        }}"#
    );
    let parsed = parse_wants(&doc)?;

    let ticks: Vec<u64> = parsed
        .subscribe
        .iter()
        .filter_map(|sub| match sub {
            Subscription::Tick(ms) => Some(*ms),
            _ => None,
        })
        .collect();
    assert_eq!(ticks, vec![500, 1000, 2000, 4000]);
    assert_eq!(ticks.len(), MAX_TICK_INTERVALS);

    let loc_watches: Vec<u64> = parsed
        .subscribe
        .iter()
        .filter_map(|sub| match sub {
            Subscription::LocWatch(ms) => Some(*ms),
            _ => None,
        })
        .collect();
    assert_eq!(
        loc_watches,
        vec![MIN_LOC_WATCH_INTERVAL_MS, 10_000, 15_000, 20_000]
    );
    assert_eq!(loc_watches.len(), MAX_LOC_WATCHES);

    assert_eq!(
        Subscription::parse("time.tick:+500").spec(),
        "time.tick:500"
    );
    assert_eq!(Subscription::parse("time.tick:00500").cap(), "time.tick");
    assert_eq!(
        Subscription::parse("loc.watch").spec(),
        format!("loc.watch:{MIN_LOC_WATCH_INTERVAL_MS}")
    );
    assert_eq!(Subscription::parse("loc.watch:+5000").cap(), "loc.watch");
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch").ok(),
        Some(MIN_LOC_WATCH_INTERVAL_MS)
    );
    assert!(parse_loc_watch_interval_ms("loc.watch:4999").is_err());

    for unknown_spec in [
        "time.tick:0",
        "time.tick:abc",
        "loc.watch:4999",
        "loc.watch:abc",
        "loc.watch.extra",
    ] {
        let sub = Subscription::Unknown(String::from(unknown_spec));
        assert!(parsed.subscribe.contains(&sub));
        assert_eq!(sub.cap(), unknown_spec);
    }

    // 5th distinct time.tick fails.
    let too_many_ticks =
        r#"{"subscribe":["time.tick:1","time.tick:2","time.tick:3","time.tick:4","time.tick:5"]}"#;
    expect_parse_err(too_many_ticks, "tick intervals")?;

    // 5th distinct loc.watch fails.
    let too_many_loc = r#"{"subscribe":["loc.watch","loc.watch:6000","loc.watch:7000","loc.watch:8000","loc.watch:9000"]}"#;
    expect_parse_err(too_many_loc, "location watches")?;
    Ok(())
}
