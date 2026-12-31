//! Contract tests pinning `WANTS_PROTOCOL.md` Section 1
//! (`## 1. Document Schema (parse_wants)`): `time.tick:<ms>` and `loc.watch`
//! leading-zero / `+` canonicalization and deduplication before interval-count
//! caps, malformed tick / `loc.watch*` specs parsing as `Subscription::Unknown`
//! without failing `parse_wants` or consuming interval caps, unknown top-level
//! and per-request key ignoring, and `args` type + `v` diagnostics.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    MAX_LOC_WATCHES, MAX_TICK_INTERVALS, MIN_LOC_WATCH_INTERVAL_MS, Request, Subscription,
    WANTS_VERSION, parse_wants,
};

#[test]
fn section_1_subscription_canonicalization_and_dedup_before_interval_limits() {
    assert_eq!(MAX_TICK_INTERVALS, 4);
    assert_eq!(MAX_LOC_WATCHES, 4);
    assert_eq!(MIN_LOC_WATCH_INTERVAL_MS, 5_000);

    let mut raw_subs = vec![
        "time.tick:500".to_owned(),
        "time.tick:00500".to_owned(),
        "time.tick:+500".to_owned(),
        "loc.watch".to_owned(),
        "loc.watch:5000".to_owned(),
        "loc.watch:005000".to_owned(),
        "loc.watch:+5000".to_owned(),
    ];
    for extra_tick in 2..=MAX_TICK_INTERVALS {
        raw_subs.push(format!("time.tick:{}", extra_tick * 1000));
        raw_subs.push(format!("time.tick:+0{}", extra_tick * 1000));
    }
    for extra_watch in 2..=MAX_LOC_WATCHES {
        raw_subs.push(format!(
            "loc.watch:{}",
            MIN_LOC_WATCH_INTERVAL_MS + (extra_watch as u64) * 1000
        ));
        raw_subs.push(format!(
            "loc.watch:+0{}",
            MIN_LOC_WATCH_INTERVAL_MS + (extra_watch as u64) * 1000
        ));
    }

    let doc = serde_json::json!({ "v": WANTS_VERSION, "subscribe": raw_subs }).to_string();
    let parsed = parse_wants(&doc);
    assert!(parsed.is_ok());
    if let Ok(wants) = parsed {
        assert!(wants.subscribe.contains(&Subscription::Tick(500)));
        assert!(wants.subscribe.contains(&Subscription::LocWatch(5_000)));
        assert_eq!(Subscription::Tick(500).spec(), "time.tick:500");
        assert_eq!(Subscription::Tick(500).cap(), "time.tick");
        assert_eq!(Subscription::LocWatch(5_000).spec(), "loc.watch:5000");
        assert_eq!(Subscription::LocWatch(5_000).cap(), "loc.watch");
        assert_eq!(
            wants
                .subscribe
                .iter()
                .filter(|s| matches!(s, Subscription::Tick(_)))
                .count(),
            MAX_TICK_INTERVALS
        );
        assert_eq!(
            wants
                .subscribe
                .iter()
                .filter(|s| matches!(s, Subscription::LocWatch(_)))
                .count(),
            MAX_LOC_WATCHES
        );
    }

    let mut too_many_ticks = Vec::new();
    for i in 1..=(MAX_TICK_INTERVALS + 1) {
        too_many_ticks.push(format!("time.tick:{}", i * 100));
    }
    let tick_over_doc = serde_json::json!({ "subscribe": too_many_ticks }).to_string();
    let tick_err = parse_wants(&tick_over_doc);
    assert!(tick_err.is_err());
    if let Err(err) = tick_err {
        assert!(err.to_string().contains("tick intervals"));
    }

    let mut too_many_watches = Vec::new();
    for i in 0..=MAX_LOC_WATCHES {
        too_many_watches.push(format!(
            "loc.watch:{}",
            MIN_LOC_WATCH_INTERVAL_MS + (i as u64) * 1000
        ));
    }
    let watch_over_doc = serde_json::json!({ "subscribe": too_many_watches }).to_string();
    let watch_err = parse_wants(&watch_over_doc);
    assert!(watch_err.is_err());
    if let Err(err) = watch_err {
        assert!(err.to_string().contains("location watches"));
    }
}

#[test]
fn section_1_malformed_tick_and_loc_watch_parse_as_unknown_and_do_not_consume_caps() {
    let malformed = [
        "time.tick:0",
        "time.tick:-5",
        "time.tick:abc",
        "time.tick:",
        "loc.watch:4999",
        "loc.watch:0",
        "loc.watch:abc",
        "loc.watch.extra",
    ];
    for spec in malformed {
        let sub = Subscription::parse(spec);
        assert_eq!(sub, Subscription::Unknown(spec.to_owned()));
        assert_eq!(sub.cap(), spec);
        assert_eq!(sub.spec(), spec);
    }

    let mut subs: Vec<String> = malformed.iter().map(|s| (*s).to_owned()).collect();
    for i in 1..=MAX_TICK_INTERVALS {
        subs.push(format!("time.tick:{}", i * 1000));
    }
    for i in 0..MAX_LOC_WATCHES {
        subs.push(format!(
            "loc.watch:{}",
            MIN_LOC_WATCH_INTERVAL_MS + (i as u64) * 1000
        ));
    }

    let doc = serde_json::json!({ "subscribe": subs }).to_string();
    let parsed = parse_wants(&doc);
    assert!(parsed.is_ok());
    if let Ok(wants) = parsed {
        let expected_unknowns: BTreeSet<Subscription> = malformed
            .iter()
            .map(|s| Subscription::Unknown((*s).to_owned()))
            .collect();
        for u in expected_unknowns {
            assert!(wants.subscribe.contains(&u));
        }
    }
}

#[test]
fn section_1_unknown_keys_ignored_order_preserved_and_args_version_diagnostics() {
    let doc = r#"{
        "v": 1,
        "extra_top_level": { "ignored": true },
        "subscribe": ["players"],
        "requests": [
            { "id": "second-in-alpha", "cap": "time.now", "extra_req_key": 42 },
            { "id": "first-in-alpha", "cap": "chat.say", "args": { "text": "hi" }, "unused": "x" }
        ]
    }"#;
    let parsed = parse_wants(doc);
    assert!(parsed.is_ok());
    if let Ok(wants) = parsed {
        assert_eq!(wants.subscribe, BTreeSet::from([Subscription::Players]));
        assert_eq!(
            wants.requests,
            vec![
                Request {
                    id: "second-in-alpha".to_owned(),
                    cap: "time.now".to_owned(),
                    args: serde_json::Value::Null,
                },
                Request {
                    id: "first-in-alpha".to_owned(),
                    cap: "chat.say".to_owned(),
                    args: serde_json::json!({ "text": "hi" }),
                },
            ]
        );
    }

    let bad_args_cases = [
        (
            r#"{"requests":[{"id":"r1","cap":"time.now","args":123}]}"#,
            "a number",
        ),
        (
            r#"{"requests":[{"id":"r1","cap":"time.now","args":"str"}]}"#,
            "a string",
        ),
        (
            r#"{"requests":[{"id":"r1","cap":"time.now","args":[1,2]}]}"#,
            "an array",
        ),
        (
            r#"{"requests":[{"id":"r1","cap":"time.now","args":true}]}"#,
            "a boolean",
        ),
    ];
    for (input, expected_diag) in bad_args_cases {
        let res = parse_wants(input);
        assert!(res.is_err());
        if let Err(err) = res {
            assert!(
                err.to_string().contains(expected_diag),
                "expected {expected_diag:?} in {err}"
            );
        }
    }

    for bad_version in [r#"{"v":null}"#, r#"{"v":1.0}"#, r#"{"v":2}"#] {
        let res = parse_wants(bad_version);
        assert!(res.is_err());
        if let Err(err) = res {
            assert!(err.to_string().contains("unsupported wants version"));
        }
    }
}
