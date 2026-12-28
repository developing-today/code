//! Contract tests for `WANTS_PROTOCOL.md` §1 (`## 1. Document Schema (parse_wants)`):
//! 1. `id_core::json_unique::parse_json_without_duplicate_keys` error-chain naming
//!    through `parse_wants` across top-level, request, nested `args`, and ignored fields,
//!    plus per-object scoping across sibling objects in arrays.
//! 2. Exact ASCII (`0x00..=0x1f`, `0x7f`) and C1 Unicode (`U+0080..=U+009F`) control-character
//!    boundaries on `request.id` vs acceptance of `0x20`, `0x7e`, and `U+00A0`.
//! 3. Exhaustive `parse_loc_watch_interval_ms` diagnostic reasons, `u64::MAX` / `u64::MAX + 1`
//!    boundaries for `time.tick` and `loc.watch`, and `subscription_refused_event` wire shape.
//!
//! Refs #20792, #20785, #7621, #7929, #28216.

use id_caps::world_caps::{
    CapError, MIN_LOC_WATCH_INTERVAL_MS, Subscription, parse_loc_watch_interval_ms, parse_wants,
    subscription_refused_event,
};

fn expect_dup_key_chain(doc: &str, expected_key: &str, label: &str) -> Result<(), String> {
    match parse_wants(doc) {
        Ok(parsed) => Err(format!(
            "{label}: expected duplicate-key rejection for {expected_key:?}, got Ok({parsed:?})"
        )),
        Err(err) => {
            let chain = format!("{err:#}");
            let expected_cause = format!("duplicate JSON object key {expected_key:?}");
            if !chain.contains("wants is not JSON") || !chain.contains(&expected_cause) {
                return Err(format!(
                    "{label}: expected error chain containing 'wants is not JSON' and {expected_cause:?}, got {chain:?}"
                ));
            }
            Ok(())
        }
    }
}

#[test]
fn parse_wants_duplicate_key_error_chain_names_exact_key_at_every_depth_and_scopes_per_object()
-> Result<(), String> {
    let dup_cases = [
        (r#"{"v":1,"v":1}"#, "v", "top-level-v"),
        (
            r#"{"subscribe":[],"subscribe":["players"]}"#,
            "subscribe",
            "top-level-subscribe",
        ),
        (
            r#"{"requests":[],"requests":[]}"#,
            "requests",
            "top-level-requests",
        ),
        (
            r#"{"requests":[{"id":"r1","cap":"time.now","id":"r2"}]}"#,
            "id",
            "request-field-id",
        ),
        (
            r#"{"requests":[{"id":"r1","cap":"kv.set","args":{"key":"k","value":{"nested":{"x":1,"x":2}}}}]}"#,
            "x",
            "deeply-nested-args",
        ),
        (
            r#"{"ignored":{"dup":1,"dup":2}}"#,
            "dup",
            "ignored-top-level-object",
        ),
        (
            r#"{"requests":[{"id":"r1","cap":"time.now","extra":{"k":1,"k":2}}]}"#,
            "k",
            "ignored-per-request-object",
        ),
    ];

    for (doc, key, label) in dup_cases {
        expect_dup_key_chain(doc, key, label)?;
    }

    // Sibling objects inside arrays may share identical key names without triggering refusal.
    let valid_siblings = r#"{
        "v": 1,
        "requests": [
            {"id": "r1", "cap": "kv.set", "args": {"items": [{"x": 1}, {"x": 2}]}},
            {"id": "r2", "cap": "kv.set", "args": {"items": [{"x": 3}, {"x": 4}]}}
        ]
    }"#;
    let parsed = parse_wants(valid_siblings)
        .map_err(|err| format!("sibling array objects must be accepted: {err:#}"))?;
    assert_eq!(parsed.requests.len(), 2);

    Ok(())
}

#[test]
fn request_id_control_char_boundaries_reject_c0_del_c1_and_accept_printable_and_nbsp()
-> Result<(), String> {
    // Rejected: NUL (0x00), TAB (0x09), US (0x1f), DEL (0x7f), C1 PAD (U+0080), NEL (U+0085), APC (U+009F).
    for (label, bad_id) in [
        ("nul", "r\u{0000}1"),
        ("tab", "r\u{0009}1"),
        ("us", "r\u{001f}1"),
        ("del", "r\u{007f}1"),
        ("c1-pad", "r\u{0080}1"),
        ("c1-nel", "r\u{0085}1"),
        ("c1-apc", "r\u{009f}1"),
    ] {
        let doc = serde_json::json!({
            "requests": [{"id": bad_id, "cap": "time.now"}]
        });
        let text = serde_json::to_string(&doc)
            .map_err(|err| format!("{label}: failed to serialize doc: {err}"))?;
        match parse_wants(&text) {
            Ok(parsed) => {
                return Err(format!(
                    "{label}: expected control-char rejection for id, got Ok({parsed:?})"
                ));
            }
            Err(err) => {
                let msg = format!("{err}");
                assert!(
                    msg.contains("without control characters"),
                    "{label}: unexpected error {msg:?}"
                );
            }
        }
    }

    // Accepted boundary characters: SPACE (0x20), TILDE (0x7e), and NBSP (U+00A0).
    for (label, ok_id) in [("space", "r 1"), ("tilde", "r~1"), ("nbsp", "r\u{00a0}1")] {
        let doc = serde_json::json!({
            "requests": [{"id": ok_id, "cap": "time.now"}]
        });
        let text = serde_json::to_string(&doc)
            .map_err(|err| format!("{label}: failed to serialize doc: {err}"))?;
        let parsed =
            parse_wants(&text).map_err(|err| format!("{label}: expected valid id, got {err:#}"))?;
        assert_eq!(parsed.requests.len(), 1);
        assert_eq!(
            parsed.requests.first().map(|req| req.id.as_str()),
            Some(ok_id)
        );
    }

    Ok(())
}

#[test]
fn loc_watch_interval_parser_u64_max_corners_and_subscription_refused_event_wire_shape()
-> Result<(), String> {
    // Exact u64::MAX succeeds for both time.tick and loc.watch; u64::MAX + 1 falls back to Unknown.
    let u64_max_str = format!("{}", u64::MAX);
    let u64_over_str = "18446744073709551616";
    let tick_max = format!("time.tick:{u64_max_str}");
    let tick_over = format!("time.tick:{u64_over_str}");
    let loc_max = format!("loc.watch:{u64_max_str}");
    let loc_over = format!("loc.watch:{u64_over_str}");

    assert_eq!(Subscription::parse(&tick_max), Subscription::Tick(u64::MAX));
    assert_eq!(
        Subscription::parse(&tick_over),
        Subscription::Unknown(tick_over.clone())
    );
    assert_eq!(
        Subscription::parse(&loc_max),
        Subscription::LocWatch(u64::MAX)
    );
    assert_eq!(
        Subscription::parse(&loc_over),
        Subscription::Unknown(loc_over.clone())
    );

    // Exhaustive parse_loc_watch_interval_ms diagnostics.
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch"),
        Ok(MIN_LOC_WATCH_INTERVAL_MS)
    );
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch:+0005000"),
        Ok(MIN_LOC_WATCH_INTERVAL_MS)
    );
    assert_eq!(parse_loc_watch_interval_ms(&loc_max), Ok(u64::MAX));

    for foreign in ["players", "loc.watcher", "loc.watch.fast", ""] {
        assert_eq!(
            parse_loc_watch_interval_ms(foreign),
            Err(CapError::bad_args_with("not a loc.watch spec")),
            "expected foreign-spec refusal for {foreign:?}"
        );
    }
    for non_numeric in ["loc.watch:", "loc.watch:abc", "loc.watch:-5000", &loc_over] {
        assert_eq!(
            parse_loc_watch_interval_ms(non_numeric),
            Err(CapError::bad_args_with(
                "loc.watch interval is not a number"
            )),
            "expected non-numeric refusal for {non_numeric:?}"
        );
    }
    for sub_floor in ["loc.watch:0", "loc.watch:1", "loc.watch:4999"] {
        assert_eq!(
            parse_loc_watch_interval_ms(sub_floor),
            Err(CapError::bad_args_with(
                "loc.watch interval below the floor"
            )),
            "expected sub-floor refusal for {sub_floor:?}"
        );
    }

    // subscription_refused_event wire shape matches Section 1 / Section 3 specification.
    let err = CapError::bad_args_with("loc.watch interval below the floor");
    let raw = subscription_refused_event("loc.watch:4999", &err);
    let parsed: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|parse_err| format!("refused event is not valid JSON: {parse_err}"))?;
    assert_eq!(
        parsed,
        serde_json::json!({
            "cap": "subscription",
            "spec": "loc.watch:4999",
            "ok": false,
            "error": "bad_args",
            "reason": "loc.watch interval below the floor",
        })
    );

    Ok(())
}
