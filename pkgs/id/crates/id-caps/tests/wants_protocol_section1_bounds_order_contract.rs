//! Section 1 (`Document Schema (parse_wants)`) boundary, pre-dedup, compact-args,
//! overflow, and canonical-order contract tests binding
//! `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md` to `id_caps::world_caps`.
//!
//! Covers Section 1 invariants not yet locked by `wants_protocol_schema_contract.rs`,
//! `wants_protocol_section1_parse_wants_edge_contract.rs`, or
//! `wants_protocol_section1_schema_quirks_contract.rs`:
//! - float `v: 1.0` and explicit `subscribe: null` / `requests: null` rejection,
//! - `MAX_WANTS_ENTRIES` pre-deduplication and per-array (non-combined) enforcement,
//! - `MAX_ARGS_BYTES` measured on compact re-serialized JSON rather than raw whitespace,
//! - `MAX_WANTS_BYTES` exact UTF-8 byte boundary (65536 accepted, 65537 rejected),
//! - `u64::MAX` acceptance vs `u64::MAX + 1` overflow fallback to `Subscription::Unknown`,
//! - `Subscription` `Ord` deterministic canonical ordering and `Wants::caps()` set union.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    MAX_ARGS_BYTES, MAX_WANTS_BYTES, MAX_WANTS_ENTRIES, MIN_LOC_WATCH_INTERVAL_MS, Subscription,
    WANTS_VERSION, parse_loc_watch_interval_ms, parse_wants,
};
use proptest::prelude::*;
use serde_json::json;

#[test]
fn float_version_and_explicit_null_arrays_are_rejected() {
    assert_eq!(WANTS_VERSION, 1);

    // JSON float 1.0 has as_u64() == None in serde_json and must be rejected.
    let float_v = parse_wants(r#"{"v":1.0}"#);
    assert!(
        float_v.is_err(),
        "float v: 1.0 must be rejected by parse_wants"
    );
    if let Err(err) = float_v {
        assert!(
            err.to_string().contains("unsupported wants version"),
            "unexpected error for float v: {err}"
        );
    }

    // Explicit null for optional array fields is rejected, unlike omitting them.
    assert!(parse_wants(r#"{"v":1}"#).is_ok());

    let null_subscribe = parse_wants(r#"{"v":1,"subscribe":null}"#);
    assert!(
        null_subscribe.is_err(),
        "subscribe: null must be rejected as non-array"
    );
    if let Err(err) = null_subscribe {
        assert!(
            err.to_string().contains("wants.subscribe must be an array"),
            "unexpected error for subscribe: null: {err}"
        );
    }

    let null_requests = parse_wants(r#"{"v":1,"requests":null}"#);
    assert!(
        null_requests.is_err(),
        "requests: null must be rejected as non-array"
    );
    if let Err(err) = null_requests {
        assert!(
            err.to_string().contains("wants.requests must be an array"),
            "unexpected error for requests: null: {err}"
        );
    }
}

#[test]
fn max_wants_entries_is_checked_pre_dedup_and_per_array() {
    // Exactly MAX_WANTS_ENTRIES identical subscriptions succeeds and deduplicates to 1.
    let exact_subs: Vec<&str> = vec!["players"; MAX_WANTS_ENTRIES];
    let exact_doc = json!({ "v": 1, "subscribe": exact_subs }).to_string();
    let parsed = parse_wants(&exact_doc);
    assert!(
        parsed.is_ok(),
        "MAX_WANTS_ENTRIES identical subscriptions must be accepted"
    );
    if let Ok(wants) = parsed {
        assert_eq!(wants.subscribe.len(), 1);
        assert!(wants.subscribe.contains(&Subscription::Players));
    }

    // MAX_WANTS_ENTRIES + 1 identical subscriptions is rejected BEFORE BTreeSet deduplication.
    let over_subs: Vec<&str> = vec!["players"; MAX_WANTS_ENTRIES + 1];
    let over_subs_doc = json!({ "v": 1, "subscribe": over_subs }).to_string();
    let over_subs_res = parse_wants(&over_subs_doc);
    assert!(
        over_subs_res.is_err(),
        "MAX_WANTS_ENTRIES + 1 identical subscriptions must be rejected pre-dedup"
    );
    if let Err(err) = over_subs_res {
        assert!(
            err.to_string()
                .contains(&format!("more than {MAX_WANTS_ENTRIES} subscriptions")),
            "unexpected error for subscribe overflow: {err}"
        );
    }

    // MAX_WANTS_ENTRIES in subscribe AND MAX_WANTS_ENTRIES in requests simultaneously succeeds
    // because MAX_WANTS_ENTRIES is enforced per array, not combined.
    let exact_reqs: Vec<serde_json::Value> = (0..MAX_WANTS_ENTRIES)
        .map(|i| json!({ "id": format!("r{i}"), "cap": "time.now" }))
        .collect();
    let combined_doc = json!({
        "v": 1,
        "subscribe": exact_subs,
        "requests": exact_reqs
    })
    .to_string();
    let combined = parse_wants(&combined_doc);
    assert!(
        combined.is_ok(),
        "MAX_WANTS_ENTRIES in both subscribe and requests simultaneously must succeed"
    );
    if let Ok(wants) = combined {
        assert_eq!(wants.subscribe.len(), 1);
        assert_eq!(wants.requests.len(), MAX_WANTS_ENTRIES);
    }

    // MAX_WANTS_ENTRIES + 1 requests is rejected.
    let over_reqs: Vec<serde_json::Value> = (0..=MAX_WANTS_ENTRIES)
        .map(|i| json!({ "id": format!("r{i}"), "cap": "time.now" }))
        .collect();
    let over_reqs_doc = json!({ "v": 1, "requests": over_reqs }).to_string();
    let over_reqs_res = parse_wants(&over_reqs_doc);
    assert!(
        over_reqs_res.is_err(),
        "MAX_WANTS_ENTRIES + 1 requests must be rejected"
    );
    if let Err(err) = over_reqs_res {
        assert!(
            err.to_string()
                .contains(&format!("more than {MAX_WANTS_ENTRIES} requests")),
            "unexpected error for requests overflow: {err}"
        );
    }
}

#[test]
fn max_args_bytes_measures_compact_serialized_value_and_allows_nested_primitives() {
    // Raw whitespace inside args exceeding MAX_ARGS_BYTES is accepted because parse_wants
    // measures serde_json::to_vec(&args), not the raw input byte span.
    let whitespace_pad = " ".repeat(MAX_ARGS_BYTES + 2048);
    let padded_doc = format!(
        r#"{{"v":1,"requests":[{{"id":"r0","cap":"chat.say","args":{{{whitespace_pad}"text":"hi","nested":[1,true,null,"x"]}}}}]}}"#
    );
    assert!(padded_doc.len() < MAX_WANTS_BYTES);
    let parsed_padded = parse_wants(&padded_doc);
    assert!(
        parsed_padded.is_ok(),
        "whitespace-padded args under compact MAX_ARGS_BYTES must be accepted"
    );
    if let Ok(wants) = parsed_padded {
        assert_eq!(wants.requests.len(), 1);
        if let Some(req) = wants.requests.first() {
            assert_eq!(
                req.args,
                json!({ "text": "hi", "nested": [1, true, null, "x"] })
            );
        }
    }

    // Exact compact MAX_ARGS_BYTES (8192) is accepted; MAX_ARGS_BYTES + 1 (8193) is rejected.
    // Compact JSON `{"p":"..."}` has 8 bytes of framing around the payload.
    let exact_payload = "a".repeat(MAX_ARGS_BYTES - 8);
    let exact_args = json!({ "p": exact_payload });
    assert_eq!(
        serde_json::to_vec(&exact_args).map_or(0, |bytes| bytes.len()),
        MAX_ARGS_BYTES
    );
    let exact_doc = json!({
        "v": 1,
        "requests": [{ "id": "r_exact", "cap": "kv.set", "args": exact_args }]
    })
    .to_string();
    assert!(
        parse_wants(&exact_doc).is_ok(),
        "compact args of exactly MAX_ARGS_BYTES must be accepted"
    );

    let over_payload = "a".repeat(MAX_ARGS_BYTES - 7);
    let over_args = json!({ "p": over_payload });
    assert_eq!(
        serde_json::to_vec(&over_args).map_or(0, |bytes| bytes.len()),
        MAX_ARGS_BYTES + 1
    );
    let over_doc = json!({
        "v": 1,
        "requests": [{ "id": "r_over", "cap": "kv.set", "args": over_args }]
    })
    .to_string();
    let over_res = parse_wants(&over_doc);
    assert!(
        over_res.is_err(),
        "compact args of MAX_ARGS_BYTES + 1 must be rejected"
    );
    if let Err(err) = over_res {
        assert!(
            err.to_string()
                .contains(&format!("request args exceed {MAX_ARGS_BYTES} bytes")),
            "unexpected error for args overflow: {err}"
        );
    }
}

#[test]
fn max_wants_bytes_exact_utf8_boundary_is_enforced() {
    let prefix = r#"{"v":1}"#;
    let exact_pad = " ".repeat(MAX_WANTS_BYTES - prefix.len());
    let exact_doc = format!("{prefix}{exact_pad}");
    assert_eq!(exact_doc.len(), MAX_WANTS_BYTES);
    assert!(
        parse_wants(&exact_doc).is_ok(),
        "document of exactly MAX_WANTS_BYTES must be accepted"
    );

    let over_doc = format!("{exact_doc} ");
    assert_eq!(over_doc.len(), MAX_WANTS_BYTES + 1);
    let over_res = parse_wants(&over_doc);
    assert!(
        over_res.is_err(),
        "document of MAX_WANTS_BYTES + 1 must be rejected"
    );
    if let Err(err) = over_res {
        assert!(
            err.to_string()
                .contains(&format!("wants exceeds {MAX_WANTS_BYTES} bytes")),
            "unexpected error for wants byte overflow: {err}"
        );
    }
}

#[test]
fn subscription_u64_max_overflow_and_canonical_btreeset_ordering() {
    let max_tick = format!("time.tick:{}", u64::MAX);
    let overflow_tick = "time.tick:18446744073709551616";
    assert_eq!(Subscription::parse(&max_tick), Subscription::Tick(u64::MAX));
    assert_eq!(
        Subscription::parse(overflow_tick),
        Subscription::Unknown(String::from(overflow_tick))
    );

    let max_loc = format!("loc.watch:{}", u64::MAX);
    let overflow_loc = "loc.watch:18446744073709551616";
    assert_eq!(
        Subscription::parse(&max_loc),
        Subscription::LocWatch(u64::MAX)
    );
    assert_eq!(parse_loc_watch_interval_ms(&max_loc), Ok(u64::MAX));
    assert_eq!(
        Subscription::parse(overflow_loc),
        Subscription::Unknown(String::from(overflow_loc))
    );
    let loc_err = parse_loc_watch_interval_ms(overflow_loc);
    assert!(loc_err.is_err());
    if let Err(err) = loc_err {
        assert_eq!(err.code(), "bad_args");
        assert_eq!(
            err.reason().map(String::as_str),
            Some("loc.watch interval is not a number")
        );
    }

    // Input order is reversed/mixed; BTreeSet<Subscription> yields deterministic variant order:
    // Players < Tick(ascending) < LocWatch(ascending) < Unknown(lexicographical).
    let doc = json!({
        "v": 1,
        "subscribe": [
            "zebra.cap",
            "loc.watch:9000",
            "alpha.cap",
            "time.tick:2000",
            "loc.watch",
            "players",
            "time.tick:500"
        ]
    })
    .to_string();
    let parsed = parse_wants(&doc);
    assert!(parsed.is_ok());
    if let Ok(wants) = parsed {
        let ordered: Vec<Subscription> = wants.subscribe.iter().cloned().collect();
        assert_eq!(
            ordered,
            vec![
                Subscription::Players,
                Subscription::Tick(500),
                Subscription::Tick(2000),
                Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS),
                Subscription::LocWatch(9000),
                Subscription::Unknown(String::from("alpha.cap")),
                Subscription::Unknown(String::from("zebra.cap")),
            ]
        );
        let specs: Vec<String> = ordered.iter().map(Subscription::spec).collect();
        assert_eq!(
            specs,
            vec![
                String::from("players"),
                String::from("time.tick:500"),
                String::from("time.tick:2000"),
                format!("loc.watch:{MIN_LOC_WATCH_INTERVAL_MS}"),
                String::from("loc.watch:9000"),
                String::from("alpha.cap"),
                String::from("zebra.cap"),
            ]
        );
    }
}

proptest! {
    #[test]
    fn prop_wants_caps_matches_union_and_preserves_request_order(
        tick_ms in 1u64..=60_000,
        loc_ms in MIN_LOC_WATCH_INTERVAL_MS..=60_000,
        req_count in 0usize..=8,
    ) {
        let requests: Vec<serde_json::Value> = (0..req_count)
            .map(|i| {
                let cap = if i % 2 == 0 { "chat.say" } else { "time.now" };
                json!({ "id": format!("req_{i}"), "cap": cap, "args": { "n": i } })
            })
            .collect();
        let doc = json!({
            "v": 1,
            "subscribe": ["players", format!("time.tick:{tick_ms}"), format!("loc.watch:{loc_ms}")],
            "requests": requests,
        })
        .to_string();

        let parsed = parse_wants(&doc);
        prop_assert!(parsed.is_ok());
        if let Ok(wants) = parsed {
            let expected_ids: Vec<String> = (0..req_count).map(|i| format!("req_{i}")).collect();
            let actual_ids: Vec<String> = wants.requests.iter().map(|r| r.id.clone()).collect();
            prop_assert_eq!(actual_ids, expected_ids);

            let mut expected_caps: BTreeSet<String> = ["players", "time.tick", "loc.watch"]
                .into_iter()
                .map(String::from)
                .collect();
            for i in 0..req_count {
                expected_caps.insert(String::from(if i % 2 == 0 {
                    "chat.say"
                } else {
                    "time.now"
                }));
            }
            prop_assert_eq!(wants.caps(), expected_caps);
        }
    }
}
