//! Contract tests for `WANTS_PROTOCOL.md` Section 1 (`## 1. Document Schema (parse_wants)`):
//! - Request `args` null/omitted equivalence, nested object round-trip, and exact
//!   `MAX_ARGS_BYTES` boundary enforcement.
//! - `Subscription::Unknown` preservation for malformed tick/loc.watch specs and
//!   control-character specs without consuming interval budgets, plus `Wants::caps()`.
//! - Empty document, explicit `v: 1`, empty arrays, and ignored unknown keys equivalence.

use std::collections::BTreeSet;
use std::error::Error;

use id_caps::world_caps::{
    MAX_ARGS_BYTES, MAX_LOC_WATCHES, MAX_NAME_BYTES, MAX_TICK_INTERVALS,
    MIN_LOC_WATCH_INTERVAL_MS, Subscription, Wants, parse_wants,
};
use serde_json::{Value, json};

#[test]
fn section_1_request_args_nested_object_and_null_roundtrip_with_exact_max_args_bytes()
-> Result<(), Box<dyn Error>> {
    // Omitted args and explicit null both normalize to Value::Null while preserving order.
    let doc = json!({
        "v": 1,
        "requests": [
            { "id": "r-omitted", "cap": "chat.history" },
            { "id": "r-null", "cap": "chat.history", "args": null },
            {
                "id": "r-nested",
                "cap": "kv.set",
                "args": {
                    "key": "prefs",
                    "value": { "flags": [true, false, 7], "label": "ok" }
                }
            }
        ]
    });
    let wants = parse_wants(&doc.to_string())?;
    assert_eq!(wants.requests.len(), 3);
    assert_eq!(wants.requests[0].id, "r-omitted");
    assert_eq!(wants.requests[0].args, Value::Null);
    assert_eq!(wants.requests[1].id, "r-null");
    assert_eq!(wants.requests[1].args, Value::Null);
    assert_eq!(wants.requests[2].id, "r-nested");
    assert_eq!(
        wants.requests[2].args,
        json!({
            "key": "prefs",
            "value": { "flags": [true, false, 7], "label": "ok" }
        })
    );

    // Exact MAX_ARGS_BYTES (8192) serialized JSON object must pass; +1 byte must fail.
    let overhead = r#"{"p":""}"#.len();
    let exact_payload = "a".repeat(MAX_ARGS_BYTES - overhead);
    let exact_args = json!({ "p": exact_payload });
    assert_eq!(serde_json::to_vec(&exact_args)?.len(), MAX_ARGS_BYTES);
    let exact_doc = json!({
        "requests": [{ "id": "exact", "cap": "kv.set", "args": exact_args }]
    });
    let parsed_exact = parse_wants(&exact_doc.to_string())?;
    assert_eq!(parsed_exact.requests.len(), 1);
    assert_eq!(parsed_exact.requests[0].id, "exact");

    let over_payload = "a".repeat(MAX_ARGS_BYTES - overhead + 1);
    let over_args = json!({ "p": over_payload });
    assert_eq!(serde_json::to_vec(&over_args)?.len(), MAX_ARGS_BYTES + 1);
    let over_doc = json!({
        "requests": [{ "id": "over", "cap": "kv.set", "args": over_args }]
    });
    let Err(err) = parse_wants(&over_doc.to_string()) else {
        return Err("expected request args over MAX_ARGS_BYTES to fail".into());
    };
    assert!(
        err.to_string().contains(&MAX_ARGS_BYTES.to_string()),
        "unexpected error: {err}"
    );
    Ok(())
}

#[test]
fn section_1_unknown_subscriptions_and_control_char_caps_preserve_exact_spec_and_cap()
-> Result<(), Box<dyn Error>> {
    // Build full valid tick and loc.watch budgets alongside malformed/unknown specs
    // to prove Unknown entries do not consume either interval budget.
    let mut subscribe: Vec<String> = Vec::new();
    for i in 1..=MAX_TICK_INTERVALS {
        subscribe.push(format!("time.tick:{}", i * 100));
    }
    for i in 0..MAX_LOC_WATCHES {
        let ms = MIN_LOC_WATCH_INTERVAL_MS + (i as u64) * 1000;
        subscribe.push(format!("loc.watch:{ms}"));
    }

    let sub_floor_loc = format!("loc.watch:{}", MIN_LOC_WATCH_INTERVAL_MS - 1);
    let unknown_specs = [
        "time.tick:0".to_owned(),
        "time.tick:-1".to_owned(),
        sub_floor_loc,
        "loc.watch.extra".to_owned(),
        "custom.sub\twith\nctrl".to_owned(),
    ];
    for spec in &unknown_specs {
        subscribe.push(spec.clone());
    }

    let max_cap = "c".repeat(MAX_NAME_BYTES);
    let ctrl_cap = "cap.with\tctrl";
    let doc = json!({
        "v": 1,
        "subscribe": subscribe,
        "requests": [
            { "id": "r1", "cap": max_cap },
            { "id": "r2", "cap": ctrl_cap }
        ]
    });
    let wants = parse_wants(&doc.to_string())?;

    for spec in &unknown_specs {
        let sub = Subscription::parse(spec);
        assert_eq!(sub, Subscription::Unknown(spec.clone()));
        assert_eq!(sub.cap(), spec.as_str());
        assert_eq!(sub.spec(), *spec);
        assert!(wants.subscribe.contains(&sub));
    }

    let caps: BTreeSet<String> = wants.caps();
    assert!(caps.contains("time.tick"));
    assert!(caps.contains("loc.watch"));
    assert!(caps.contains(&max_cap));
    assert!(caps.contains(ctrl_cap));
    for spec in &unknown_specs {
        assert!(caps.contains(spec));
    }

    // Request id rejects control characters even when cap allows them.
    let bad_id_doc = json!({
        "requests": [{ "id": "bad\tid", "cap": ctrl_cap }]
    });
    assert!(parse_wants(&bad_id_doc.to_string()).is_err());

    // Request cap exceeding MAX_NAME_BYTES is rejected.
    let over_cap = "c".repeat(MAX_NAME_BYTES + 1);
    let over_cap_doc = json!({
        "requests": [{ "id": "r-over", "cap": over_cap }]
    });
    assert!(parse_wants(&over_cap_doc.to_string()).is_err());
    Ok(())
}

#[test]
fn section_1_empty_document_and_empty_arrays_with_explicit_v1_are_equivalent()
-> Result<(), Box<dyn Error>> {
    let variants = [
        "{}",
        r#"{"v":1}"#,
        r#"{"v":1,"subscribe":[],"requests":[]}"#,
        r#"{"v":1,"extra_top":{"ignored":[1,true,"x"]}}"#,
    ];
    for raw in variants {
        let parsed = parse_wants(raw)?;
        assert_eq!(parsed, Wants::default());
        assert!(parsed.subscribe.is_empty());
        assert!(parsed.requests.is_empty());
        assert!(parsed.caps().is_empty());
    }
    Ok(())
}
