//! Contract tests for `WANTS_PROTOCOL.md` Section 1 (`parse_wants`):
//! duplicate JSON key rejection (top-level and nested `args`), strict `v` and
//! `args` type enforcement, request `id` vs `cap` validation, and
//! `Subscription::parse`/`spec`/`cap` canonicalization and deduplication.

use id_caps::world_caps::{MIN_LOC_WATCH_INTERVAL_MS, Subscription, parse_wants};

#[test]
fn section1_rejects_duplicate_json_keys_and_invalid_version_or_args_types() {
    let dup_top = r#"{"v":1,"v":1,"subscribe":[]}"#;
    assert!(parse_wants(dup_top).is_err());

    let dup_nested_args =
        r#"{"v":1,"requests":[{"id":"r0","cap":"chat.say","args":{"text":"a","text":"b"}}]}"#;
    assert!(parse_wants(dup_nested_args).is_err());

    for bad_version in [
        r#"{"v":2}"#,
        r#"{"v":0}"#,
        r#"{"v":1.0}"#,
        r#"{"v":null}"#,
        r#"{"v":"1"}"#,
    ] {
        assert!(parse_wants(bad_version).is_err());
    }

    for bad_args in [
        r#"{"requests":[{"id":"r0","cap":"chat.say","args":123}]}"#,
        r#"{"requests":[{"id":"r0","cap":"chat.say","args":"hi"}]}"#,
        r#"{"requests":[{"id":"r0","cap":"chat.say","args":[1,2]}]}"#,
        r#"{"requests":[{"id":"r0","cap":"chat.say","args":true}]}"#,
    ] {
        assert!(parse_wants(bad_args).is_err());
    }

    let ok_omitted_and_null_args = parse_wants(
        r#"{"extra_top":true,"requests":[{"id":"r0","cap":"time.now","extra_req":42},{"id":"r1","cap":"time.now","args":null}]}"#,
    );
    assert!(ok_omitted_and_null_args.is_ok());
    if let Ok(wants) = ok_omitted_and_null_args {
        assert_eq!(wants.requests.len(), 2);
        assert_eq!(wants.requests[0].id, "r0");
        assert!(wants.requests[0].args.is_null());
        assert_eq!(wants.requests[1].id, "r1");
        assert!(wants.requests[1].args.is_null());
    }
}

#[test]
fn section1_subscription_canonicalization_dedup_and_unknown_fallback() {
    let raw = r#"{
        "v": 1,
        "subscribe": [
            "players",
            "time.tick:00500",
            "time.tick:+500",
            "time.tick:500",
            "time.tick:0",
            "time.tick:abc",
            "loc.watch",
            "loc.watch:05000",
            "loc.watch:+5000",
            "loc.watch:4999",
            "custom.sub"
        ]
    }"#;

    let parsed = parse_wants(raw);
    assert!(parsed.is_ok());
    if let Ok(wants) = parsed {
        assert!(wants.subscribe.contains(&Subscription::Players));
        assert!(wants.subscribe.contains(&Subscription::Tick(500)));
        assert!(
            wants
                .subscribe
                .contains(&Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS))
        );
        assert!(
            wants
                .subscribe
                .contains(&Subscription::Unknown("time.tick:0".to_owned()))
        );
        assert!(
            wants
                .subscribe
                .contains(&Subscription::Unknown("time.tick:abc".to_owned()))
        );
        assert!(
            wants
                .subscribe
                .contains(&Subscription::Unknown("loc.watch:4999".to_owned()))
        );
        assert!(
            wants
                .subscribe
                .contains(&Subscription::Unknown("custom.sub".to_owned()))
        );
        assert_eq!(wants.subscribe.len(), 7);
    }

    assert_eq!(Subscription::parse("players").spec(), "players");
    assert_eq!(Subscription::parse("players").cap(), "players");
    assert_eq!(
        Subscription::parse("time.tick:00500").spec(),
        "time.tick:500"
    );
    assert_eq!(Subscription::parse("time.tick:+500").cap(), "time.tick");
    assert_eq!(Subscription::parse("loc.watch").spec(), "loc.watch:5000");
    assert_eq!(Subscription::parse("loc.watch:+5000").cap(), "loc.watch");
    assert_eq!(
        Subscription::parse("loc.watch:4999").cap(),
        "loc.watch:4999"
    );
}

#[test]
fn section1_request_id_control_char_rejection_vs_cap_and_duplicate_id() {
    assert!(parse_wants(r#"{"requests":[{"id":"bad\nid","cap":"time.now"}]}"#).is_err());
    assert!(parse_wants(r#"{"requests":[{"id":"bad\tid","cap":"time.now"}]}"#).is_err());
    assert!(
        parse_wants(
            r#"{"requests":[{"id":"dup","cap":"time.now"},{"id":"dup","cap":"random.u64"}]}"#
        )
        .is_err()
    );
    assert!(parse_wants(r#"{"subscribe":null}"#).is_err());
    assert!(parse_wants(r#"{"requests":null}"#).is_err());

    let parsed_ctrl_cap =
        parse_wants(r#"{"subscribe":["sub\tctrl"],"requests":[{"id":"ok_id","cap":"cap\tctrl"}]}"#);
    assert!(parsed_ctrl_cap.is_ok());
    if let Ok(wants) = parsed_ctrl_cap {
        assert_eq!(wants.requests.len(), 1);
        assert_eq!(wants.requests[0].cap, "cap\tctrl");
        assert!(
            wants
                .subscribe
                .contains(&Subscription::Unknown("sub\tctrl".to_owned()))
        );
    }
}
