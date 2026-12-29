//! Contract tests for `WANTS_PROTOCOL.md` Section 1 (`## 1. Document Schema (parse_wants)`):
//! - `time.tick:<ms>` positive `u64` boundary values (`1` and `u64::MAX`), leading-zero /
//!   leading-`+` canonicalization and deduplication, and overflow/whitespace fallback to
//!   `Subscription::Unknown`.
//! - Cross-check of malformed `loc.watch*` specs through `parse_wants`,
//!   `parse_loc_watch_interval_ms`, and `subscription_refused_event` (`error: "bad_args"`).
//! - Unknown per-request keys silently ignored, duplicate request `id` rejection across
//!   distinct caps, and duplicate `cap` acceptance with deduplication in `Wants::caps()`.

use std::error::Error;

use id_caps::world_caps::{
    MAX_TICK_INTERVALS, MIN_LOC_WATCH_INTERVAL_MS, Subscription, parse_loc_watch_interval_ms,
    parse_wants, subscription_refused_event,
};
use serde_json::{Value, json};

#[test]
fn section_1_time_tick_boundary_values_and_plus_leading_zero_canonicalization()
-> Result<(), Box<dyn Error>> {
    let max_u64 = u64::MAX;
    let doc = json!({
        "v": 1,
        "subscribe": [
            "time.tick:1",
            "time.tick:00001",
            "time.tick:+1",
            format!("time.tick:{max_u64}"),
            format!("time.tick:+0{max_u64}"),
            "time.tick:18446744073709551616",
            "time.tick:0",
            "time.tick: 100",
            "time.tick:100 "
        ]
    });
    let wants = parse_wants(&doc.to_string())?;

    // Only two distinct valid tick intervals (1 and u64::MAX) remain after dedup.
    let valid_ticks: Vec<u64> = wants
        .subscribe
        .iter()
        .filter_map(|sub| match sub {
            Subscription::Tick(ms) => Some(*ms),
            _ => None,
        })
        .collect();
    assert_eq!(valid_ticks, vec![1, max_u64]);
    assert!(valid_ticks.len() <= MAX_TICK_INTERVALS);

    assert_eq!(Subscription::Tick(1).spec(), "time.tick:1");
    assert_eq!(
        Subscription::Tick(max_u64).spec(),
        format!("time.tick:{max_u64}")
    );

    // Overflow, zero, and whitespace-padded specs parse as Unknown.
    for raw in [
        "time.tick:18446744073709551616",
        "time.tick:0",
        "time.tick: 100",
        "time.tick:100 ",
    ] {
        let sub = Subscription::parse(raw);
        assert_eq!(sub, Subscription::Unknown(raw.to_owned()));
        assert!(wants.subscribe.contains(&sub));
    }
    Ok(())
}

#[test]
fn section_1_loc_watch_invalid_specs_produce_bad_args_subscription_refused_event()
-> Result<(), Box<dyn Error>> {
    let sub_floor = format!("loc.watch:{}", MIN_LOC_WATCH_INTERVAL_MS - 1);
    let invalid_specs = [
        "loc.watch:0",
        sub_floor.as_str(),
        "loc.watch:abc",
        "loc.watch_extra",
    ];
    let doc = json!({
        "v": 1,
        "subscribe": invalid_specs
    });
    let wants = parse_wants(&doc.to_string())?;

    for spec in invalid_specs {
        let sub = Subscription::parse(spec);
        assert_eq!(sub, Subscription::Unknown(spec.to_owned()));
        assert!(wants.subscribe.contains(&sub));

        let Err(cap_err) = parse_loc_watch_interval_ms(spec) else {
            return Err(format!("expected {spec:?} to fail parse_loc_watch_interval_ms").into());
        };
        let wire = subscription_refused_event(spec, &cap_err);
        let parsed: Value = serde_json::from_str(&wire)?;
        assert_eq!(parsed["cap"], "subscription");
        assert_eq!(parsed["spec"], spec);
        assert_eq!(parsed["ok"], false);
        assert_eq!(parsed["error"], "bad_args");
        assert!(
            parsed["reason"]
                .as_str()
                .is_some_and(|reason| !reason.is_empty()),
            "expected non-empty advisory reason for {spec:?}: {wire}"
        );
    }
    Ok(())
}

#[test]
fn section_1_request_duplicate_id_and_unknown_per_request_keys_behavior()
-> Result<(), Box<dyn Error>> {
    // Unknown per-request keys are silently ignored; order and duplicate caps are preserved.
    let doc = json!({
        "v": 1,
        "requests": [
            {
                "id": "req-a",
                "cap": "chat.say",
                "args": { "text": "first" },
                "extra_array": [1, 2, 3],
                "meta": { "ignored": true }
            },
            {
                "id": "req-b",
                "cap": "chat.say",
                "args": { "text": "second" },
                "unknown_flag": false
            }
        ]
    });
    let wants = parse_wants(&doc.to_string())?;
    assert_eq!(wants.requests.len(), 2);
    assert_eq!(wants.requests[0].id, "req-a");
    assert_eq!(wants.requests[0].cap, "chat.say");
    assert_eq!(wants.requests[0].args, json!({ "text": "first" }));
    assert_eq!(wants.requests[1].id, "req-b");
    assert_eq!(wants.requests[1].cap, "chat.say");
    assert_eq!(wants.requests[1].args, json!({ "text": "second" }));

    let caps = wants.caps();
    assert_eq!(caps.len(), 1);
    assert!(caps.contains("chat.say"));

    // Duplicate request id is rejected even when caps differ.
    let dup_id_doc = json!({
        "requests": [
            { "id": "dup", "cap": "chat.say" },
            { "id": "dup", "cap": "chat.history" }
        ]
    });
    let Err(err) = parse_wants(&dup_id_doc.to_string()) else {
        return Err("expected duplicate request id to fail parse_wants".into());
    };
    assert!(
        err.to_string().contains("duplicate request id"),
        "unexpected error: {err}"
    );
    Ok(())
}
