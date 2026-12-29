//! Contract tests pinning undocumented `WANTS_PROTOCOL.md` Section 1
//! (`parse_wants`) schema quirks against `id_caps::world_caps`
//! (`Refs #7621`, `Refs #7929`, `Refs #2341`, `Refs #20792`, `Refs #1068`).

use id_caps::world_caps::{
    MIN_LOC_WATCH_INTERVAL_MS, Subscription, parse_loc_watch_interval_ms, parse_wants,
};

#[test]
fn parse_wants_silently_ignores_unknown_top_level_and_request_fields() {
    let doc = r#"{
        "v": 1,
        "unknown_top_level": { "nested": true },
        "subscribe": ["players"],
        "requests": [
            {
                "id": "r0",
                "cap": "chat.say",
                "args": { "text": "hi" },
                "unknown_request_field": 42
            }
        ]
    }"#;

    let parsed = parse_wants(doc);
    assert!(parsed.is_ok());
    if let Ok(wants) = parsed {
        assert_eq!(wants.subscribe.len(), 1);
        assert!(wants.subscribe.contains(&Subscription::Players));
        assert_eq!(wants.requests.len(), 1);
        assert_eq!(wants.requests[0].id, "r0");
        assert_eq!(wants.requests[0].cap, "chat.say");
    }
}

#[test]
fn parse_wants_rejects_control_chars_in_request_id_but_accepts_them_in_cap_and_subscribe() {
    // Control characters are rejected in `request.id`.
    let bad_id = r#"{
        "v": 1,
        "requests": [{ "id": "r\n0", "cap": "chat.say" }]
    }"#;
    assert!(parse_wants(bad_id).is_err());

    // Drift pinned: `parse_wants` does not check `char::is_control` on `request.cap`
    // or `subscribe` specs (only `1..=MAX_NAME_BYTES`).
    let ctrl_cap_and_sub = r#"{
        "v": 1,
        "subscribe": ["custom\nsub"],
        "requests": [{ "id": "r0", "cap": "chat\nsay" }]
    }"#;
    let parsed = parse_wants(ctrl_cap_and_sub);
    assert!(parsed.is_ok());
    if let Ok(wants) = parsed {
        assert!(
            wants
                .subscribe
                .contains(&Subscription::Unknown("custom\nsub".to_owned()))
        );
        assert_eq!(wants.requests[0].cap, "chat\nsay");
    }
}

#[test]
fn subscription_parse_canonicalizes_plus_and_leading_zeros_via_u64_parse() {
    // Both `time.tick:<ms>` and `loc.watch:<ms>` delegate to `str::parse::<u64>()`,
    // so `+` signs and leading zeros parse, deduplicate, and canonicalize via `spec()`.
    let doc = r#"{
        "v": 1,
        "subscribe": [
            "time.tick:1000",
            "time.tick:+1000",
            "time.tick:001000",
            "loc.watch",
            "loc.watch:+5000",
            "loc.watch:005000"
        ]
    }"#;

    let parsed = parse_wants(doc);
    assert!(parsed.is_ok());
    if let Ok(wants) = parsed {
        assert_eq!(wants.subscribe.len(), 2);
        assert!(wants.subscribe.contains(&Subscription::Tick(1_000)));
        assert!(
            wants
                .subscribe
                .contains(&Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS))
        );
        assert_eq!(Subscription::Tick(1_000).spec(), "time.tick:1000");
        assert_eq!(
            Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS).spec(),
            "loc.watch:5000"
        );
    }

    assert_eq!(parse_loc_watch_interval_ms("loc.watch:+5000"), Ok(5_000));
    assert_eq!(parse_loc_watch_interval_ms("loc.watch:005000"), Ok(5_000));
}

#[test]
fn parse_wants_rejects_duplicate_keys_and_non_object_args() {
    // Duplicate keys are rejected anywhere in the document (#7621).
    let dup_top = r#"{"v": 1, "v": 1}"#;
    assert!(parse_wants(dup_top).is_err());

    let dup_nested =
        r#"{"v": 1, "requests": [{"id": "r0", "cap": "chat.say", "args": {"a": 1, "a": 2}}]}"#;
    assert!(parse_wants(dup_nested).is_err());

    // Non-object / non-null request args are rejected (#7929).
    for bad_args in [
        r#"{"v": 1, "requests": [{"id": "r0", "cap": "chat.say", "args": 123}]}"#,
        r#"{"v": 1, "requests": [{"id": "r0", "cap": "chat.say", "args": "str"}]}"#,
        r#"{"v": 1, "requests": [{"id": "r0", "cap": "chat.say", "args": [1, 2]}]}"#,
        r#"{"v": 1, "requests": [{"id": "r0", "cap": "chat.say", "args": true}]}"#,
    ] {
        assert!(parse_wants(bad_args).is_err());
    }

    // Null or omitted args are accepted.
    let null_args = r#"{"v": 1, "requests": [{"id": "r0", "cap": "chat.say", "args": null}]}"#;
    assert!(parse_wants(null_args).is_ok());
}
