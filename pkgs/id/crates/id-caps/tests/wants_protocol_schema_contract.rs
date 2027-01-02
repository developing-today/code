//! Section 1 (`Document Schema (parse_wants)`) contract tests binding
//! `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md` to `id_caps::world_caps`.
//!
//! Verifies every parsing rule and boundary in Section 1 of `WANTS_PROTOCOL.md`:
//! - top-level object and optional `v == WANTS_VERSION` validation,
//! - duplicate JSON key rejection at top level, request level, and nested `args`,
//! - `MAX_WANTS_BYTES`, `MAX_WANTS_ENTRIES`, `MAX_NAME_BYTES`, `MAX_ARGS_BYTES`,
//! - `subscribe` `BTreeSet` deduplication, `Subscription::parse`/`cap`/`spec`,
//!   `MAX_TICK_INTERVALS`, `MAX_LOC_WATCHES`, and `MIN_LOC_WATCH_INTERVAL_MS`,
//! - `requests` ordering, required `id`/`cap`, control-character rejection,
//!   duplicate `id` rejection, `args` object-or-null rule, and `Wants::caps()`.
//! - opt-in unknown-key diagnostics with exact JSON Pointer paths.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    MAX_ARGS_BYTES, MAX_LOC_WATCHES, MAX_NAME_BYTES, MAX_TICK_INTERVALS, MAX_WANTS_BYTES,
    MAX_WANTS_ENTRIES, MIN_LOC_WATCH_INTERVAL_MS, Request, Subscription, WANTS_VERSION, Wants,
    WantsDiagnostic, parse_wants, parse_wants_with_diagnostics,
};
use proptest::prelude::*;
use serde_json::json;

#[test]
fn canonical_example_and_minimal_documents_parse_cleanly() {
    let example = r#"{
        "v": 1,
        "subscribe": ["time.tick:1000", "players"],
        "requests": [
            { "id": "r0", "cap": "chat.say", "args": { "text": "hello" } }
        ]
    }"#;
    let parsed = parse_wants(example);
    assert!(parsed.is_ok(), "canonical Section 1 example must parse");
    if let Ok(wants) = parsed {
        assert_eq!(
            wants.subscribe,
            [Subscription::Players, Subscription::Tick(1000)]
                .into_iter()
                .collect()
        );
        assert_eq!(
            wants.requests,
            vec![Request {
                id: String::from("r0"),
                cap: String::from("chat.say"),
                args: json!({ "text": "hello" }),
            }]
        );
        let expected_caps: BTreeSet<String> = ["players", "time.tick", "chat.say"]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(wants.caps(), expected_caps);
    }

    // Empty object (omitted v, subscribe, requests) yields Wants::default().
    let empty = parse_wants("{}");
    assert_eq!(empty.ok(), Some(Wants::default()));
}

#[test]
fn unknown_wants_keys_are_ignored_by_default_and_reported_on_opt_in() -> Result<(), String> {
    let doc = r#"{
        "v": 1,
        "subscribes": ["players"],
        "requests": [
            {
                "id": "r0",
                "cap": "time.now",
                "arg": "typo",
                "future/key~": true,
                "args": {"capability-specific": true}
            }
        ]
    }"#;

    let default_wants =
        parse_wants(doc).map_err(|error| format!("legacy parse failed: {error:#}"))?;
    let (diagnostic_wants, diagnostics) = parse_wants_with_diagnostics(doc)
        .map_err(|error| format!("diagnostic parse failed: {error:#}"))?;
    assert_eq!(diagnostic_wants, default_wants);
    assert_eq!(
        diagnostics,
        vec![
            WantsDiagnostic {
                path: "/requests/0/arg".to_owned(),
                key: "arg".to_owned(),
            },
            WantsDiagnostic {
                path: "/requests/0/future~1key~0".to_owned(),
                key: "future/key~".to_owned(),
            },
            WantsDiagnostic {
                path: "/subscribes".to_owned(),
                key: "subscribes".to_owned(),
            },
        ]
    );
    assert_eq!(
        diagnostics[0].to_string(),
        "unknown wants key \"arg\" at /requests/0/arg"
    );
    Ok(())
}

#[test]
fn valid_wants_documents_have_no_diagnostics() -> Result<(), String> {
    let doc = r#"{"v":1,"subscribe":["players"],"requests":[{"id":"r0","cap":"time.now","args":{"timezone":"UTC"}}]}"#;
    let (diagnostic_wants, diagnostics) = parse_wants_with_diagnostics(doc)
        .map_err(|error| format!("diagnostic parse failed: {error:#}"))?;
    let default_wants =
        parse_wants(doc).map_err(|error| format!("default parse failed: {error:#}"))?;
    assert_eq!(diagnostic_wants, default_wants);
    assert!(
        diagnostics.is_empty(),
        "valid wants must not warn: {diagnostics:?}"
    );
    Ok(())
}

#[test]
fn duplicate_keys_are_rejected_before_unknown_key_diagnostics() -> Result<(), String> {
    let duplicate_unknown = r#"{"subscribes":true,"subscribes":false}"#;
    let error = match parse_wants_with_diagnostics(duplicate_unknown) {
        Err(error) => error,
        Ok(_) => return Err("duplicate unknown keys were accepted".to_owned()),
    };
    assert!(
        format!("{error:#}").to_lowercase().contains("duplicate"),
        "duplicate-key parser must reject before reporting unknown fields: {error:#}"
    );
    Ok(())
}

#[test]
fn version_and_top_level_object_rules_are_enforced() {
    assert_eq!(WANTS_VERSION, 1);
    assert!(parse_wants(r#"{"v":1}"#).is_ok());

    for bad in [
        r#"{"v":0}"#,
        r#"{"v":2}"#,
        r#"{"v":-1}"#,
        r#"{"v":"1"}"#,
        r#"{"v":null}"#,
        r#"{"v":true}"#,
        r#"{"v":1.5}"#,
        "[]",
        "null",
        "true",
        "42",
        r#""wants""#,
        "{not-json}",
    ] {
        assert!(
            parse_wants(bad).is_err(),
            "document {bad} must be rejected by parse_wants"
        );
    }
}

#[test]
fn duplicate_json_keys_are_rejected_at_every_nesting_level() {
    for dup in [
        r#"{"v":2,"v":1}"#,
        r#"{"subscribe":[],"subscribe":["players"]}"#,
        r#"{"requests":[],"requests":[]}"#,
        r#"{"requests":[{"id":"r1","id":"r2","cap":"time.now"}]}"#,
        r#"{"requests":[{"id":"r1","cap":"chat.say","args":{"text":"a","text":"b"}}]}"#,
        r#"{"requests":[{"id":"r1","cap":"kv.set","args":{"nested":{"k":1,"k":2}}}]}"#,
    ] {
        assert!(
            parse_wants(dup).is_err(),
            "duplicate-key document {dup} must be rejected"
        );
    }
}

#[test]
fn subscription_dedup_tick_and_loc_watch_bounds_are_enforced() {
    // Bare "loc.watch" canonicalizes to MIN_LOC_WATCH_INTERVAL_MS and deduplicates with explicit form.
    assert_eq!(
        Subscription::parse("loc.watch"),
        Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS)
    );
    assert_eq!(
        Subscription::parse("loc.watch").spec(),
        format!("loc.watch:{MIN_LOC_WATCH_INTERVAL_MS}")
    );
    assert_eq!(Subscription::parse("loc.watch").cap(), "loc.watch");
    assert_eq!(Subscription::parse("players").cap(), "players");
    assert_eq!(Subscription::parse("players").spec(), "players");
    assert_eq!(Subscription::parse("time.tick:500").cap(), "time.tick");
    assert_eq!(Subscription::parse("time.tick:500").spec(), "time.tick:500");

    // Sub-floor loc.watch and zero-ms time.tick become Subscription::Unknown at parse time.
    let sub_floor = format!("loc.watch:{}", MIN_LOC_WATCH_INTERVAL_MS - 1);
    assert_eq!(
        Subscription::parse(&sub_floor),
        Subscription::Unknown(sub_floor.clone())
    );
    assert_eq!(
        Subscription::parse("time.tick:0"),
        Subscription::Unknown(String::from("time.tick:0"))
    );

    // Exactly MAX_TICK_INTERVALS distinct ticks (plus a duplicate) succeeds.
    let mut tick_specs: Vec<String> = (1..=MAX_TICK_INTERVALS)
        .map(|i| format!("time.tick:{}", i * 1000))
        .collect();
    tick_specs.push(String::from("time.tick:1000"));
    let ok_ticks = json!({ "v": 1, "subscribe": tick_specs }).to_string();
    assert!(parse_wants(&ok_ticks).is_ok());

    // MAX_TICK_INTERVALS + 1 distinct ticks is rejected.
    let too_many_ticks: Vec<String> = (1..=MAX_TICK_INTERVALS + 1)
        .map(|i| format!("time.tick:{}", i * 1000))
        .collect();
    let bad_ticks = json!({ "v": 1, "subscribe": too_many_ticks }).to_string();
    assert!(parse_wants(&bad_ticks).is_err());

    // Exactly MAX_LOC_WATCHES distinct loc.watch intervals (bare + explicit dedup) succeeds.
    let mut loc_specs: Vec<String> = (0..MAX_LOC_WATCHES)
        .map(|i| {
            format!(
                "loc.watch:{}",
                MIN_LOC_WATCH_INTERVAL_MS + u64::try_from(i).unwrap_or(0) * 1000
            )
        })
        .collect();
    loc_specs.push(String::from("loc.watch"));
    let ok_locs = json!({ "v": 1, "subscribe": loc_specs }).to_string();
    assert!(parse_wants(&ok_locs).is_ok());

    // MAX_LOC_WATCHES + 1 distinct loc.watch intervals is rejected.
    let too_many_locs: Vec<String> = (0..=MAX_LOC_WATCHES)
        .map(|i| {
            format!(
                "loc.watch:{}",
                MIN_LOC_WATCH_INTERVAL_MS + u64::try_from(i).unwrap_or(0) * 1000
            )
        })
        .collect();
    let bad_locs = json!({ "v": 1, "subscribe": too_many_locs }).to_string();
    assert!(parse_wants(&bad_locs).is_err());
}

#[test]
fn request_id_cap_args_type_and_size_bounds_are_enforced() {
    // Omitted args and null args both normalize to Value::Null; order is preserved.
    let ordered = json!({
        "v": 1,
        "requests": [
            { "id": "b", "cap": "time.now" },
            { "id": "a", "cap": "random.u64", "args": null }
        ]
    })
    .to_string();
    let parsed = parse_wants(&ordered);
    assert!(parsed.is_ok());
    if let Ok(wants) = parsed {
        let ids: Vec<&str> = wants.requests.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, vec!["b", "a"]);
        assert!(wants.requests[0].args.is_null());
        assert!(wants.requests[1].args.is_null());
    }

    // Non-object / non-null args are rejected.
    for bad_args in [json!(42), json!("text"), json!([1, 2]), json!(true)] {
        let doc = json!({
            "v": 1,
            "requests": [{ "id": "r1", "cap": "records.read", "args": bad_args }]
        })
        .to_string();
        assert!(
            parse_wants(&doc).is_err(),
            "non-object args {bad_args} must be rejected"
        );
    }

    // Duplicate request ids, empty ids/caps, control chars in id, and >MAX_NAME_BYTES are rejected.
    let max_name = "a".repeat(MAX_NAME_BYTES);
    let over_name = "a".repeat(MAX_NAME_BYTES + 1);
    let ok_max_name = json!({
        "v": 1,
        "subscribe": [max_name],
        "requests": [{ "id": max_name, "cap": max_name }]
    })
    .to_string();
    assert!(parse_wants(&ok_max_name).is_ok());

    for bad_doc in [
        json!({ "requests": [{ "id": "r1", "cap": "time.now" }, { "id": "r1", "cap": "time.now" }] }).to_string(),
        json!({ "requests": [{ "id": "", "cap": "time.now" }] }).to_string(),
        json!({ "requests": [{ "id": "r1", "cap": "" }] }).to_string(),
        json!({ "requests": [{ "id": "r\n1", "cap": "time.now" }] }).to_string(),
        json!({ "requests": [{ "id": "r\t1", "cap": "time.now" }] }).to_string(),
        json!({ "requests": [{ "id": "r\u{0000}1", "cap": "time.now" }] }).to_string(),
        json!({ "requests": [{ "id": over_name, "cap": "time.now" }] }).to_string(),
        json!({ "requests": [{ "id": "r1", "cap": over_name }] }).to_string(),
        json!({ "subscribe": [""] }).to_string(),
        json!({ "subscribe": [over_name] }).to_string(),
    ] {
        assert!(parse_wants(&bad_doc).is_err(), "expected error for {bad_doc}");
    }

    // Exact MAX_WANTS_ENTRIES boundary for both subscribe and requests.
    let ok_subs: Vec<&str> = vec!["players"; MAX_WANTS_ENTRIES];
    let ok_reqs: Vec<serde_json::Value> = (0..MAX_WANTS_ENTRIES)
        .map(|i| json!({ "id": format!("r{i}"), "cap": "time.now" }))
        .collect();
    assert!(parse_wants(&json!({ "subscribe": ok_subs, "requests": ok_reqs }).to_string()).is_ok());

    let over_subs: Vec<&str> = vec!["players"; MAX_WANTS_ENTRIES + 1];
    assert!(parse_wants(&json!({ "subscribe": over_subs }).to_string()).is_err());

    let over_reqs: Vec<serde_json::Value> = (0..=MAX_WANTS_ENTRIES)
        .map(|i| json!({ "id": format!("r{i}"), "cap": "time.now" }))
        .collect();
    assert!(parse_wants(&json!({ "requests": over_reqs }).to_string()).is_err());

    // Exact MAX_ARGS_BYTES boundary (`{"k":"<payload>"}` has 8 bytes of JSON framing).
    let exact_args = json!({ "k": "x".repeat(MAX_ARGS_BYTES - 8) });
    assert_eq!(
        serde_json::to_vec(&exact_args).map_or(0, |b| b.len()),
        MAX_ARGS_BYTES
    );
    assert!(
        parse_wants(
            &json!({ "requests": [{ "id": "r1", "cap": "kv.set", "args": exact_args }] })
                .to_string()
        )
        .is_ok()
    );
    let over_args = json!({ "k": "x".repeat(MAX_ARGS_BYTES - 7) });
    assert_eq!(
        serde_json::to_vec(&over_args).map_or(0, |b| b.len()),
        MAX_ARGS_BYTES + 1
    );
    assert!(
        parse_wants(
            &json!({ "requests": [{ "id": "r1", "cap": "kv.set", "args": over_args }] })
                .to_string()
        )
        .is_err()
    );

    // Exact MAX_WANTS_BYTES boundary (whitespace padding inside a valid JSON object).
    let exact_doc = format!("{{{}}}", " ".repeat(MAX_WANTS_BYTES - 2));
    assert_eq!(exact_doc.len(), MAX_WANTS_BYTES);
    assert!(parse_wants(&exact_doc).is_ok());
    let over_doc = format!("{{{}}}", " ".repeat(MAX_WANTS_BYTES - 1));
    assert_eq!(over_doc.len(), MAX_WANTS_BYTES + 1);
    assert!(parse_wants(&over_doc).is_err());
}

proptest! {
    #[test]
    fn valid_single_request_documents_round_trip_id_cap_and_caps_set(
        id in "[a-zA-Z0-9._-]{1,32}",
        cap in "[a-z][a-z0-9._-]{0,31}",
        tick_ms in 1u64..1_000_000u64,
        loc_ms in MIN_LOC_WATCH_INTERVAL_MS..1_000_000u64,
    ) {
        let doc = json!({
            "v": WANTS_VERSION,
            "subscribe": [
                "players",
                format!("time.tick:{tick_ms}"),
                format!("loc.watch:{loc_ms}"),
            ],
            "requests": [
                { "id": id, "cap": cap, "args": { "ok": true } }
            ]
        })
        .to_string();
        let parsed = parse_wants(&doc);
        prop_assert!(parsed.is_ok());
        if let Ok(wants) = parsed {
            prop_assert_eq!(wants.requests.len(), 1);
            prop_assert_eq!(&wants.requests[0].id, &id);
            prop_assert_eq!(&wants.requests[0].cap, &cap);
            prop_assert!(wants.subscribe.contains(&Subscription::Players));
            prop_assert!(wants.subscribe.contains(&Subscription::Tick(tick_ms)));
            prop_assert!(wants.subscribe.contains(&Subscription::LocWatch(loc_ms)));
            let caps = wants.caps();
            prop_assert!(caps.contains("players"));
            prop_assert!(caps.contains("time.tick"));
            prop_assert!(caps.contains("loc.watch"));
            prop_assert!(caps.contains(&cap));
        }
    }
}
