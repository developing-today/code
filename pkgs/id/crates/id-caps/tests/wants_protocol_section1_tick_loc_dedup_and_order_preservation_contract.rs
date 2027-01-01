//! Contract tests for `WANTS_PROTOCOL.md` Section 1 (`parse_wants`):
//! post-dedup `MAX_TICK_INTERVALS` and `MAX_LOC_WATCHES` counting,
//! pre-dedup `MAX_WANTS_ENTRIES` enforcement, `requests` order preservation,
//! and exact `MAX_NAME_BYTES` and `MAX_ARGS_BYTES` (compact vs raw whitespace)
//! boundaries.

use id_caps::world_caps::{
    MAX_ARGS_BYTES, MAX_LOC_WATCHES, MAX_NAME_BYTES, MAX_TICK_INTERVALS, MAX_WANTS_ENTRIES,
    Subscription, parse_wants,
};

#[test]
fn section1_tick_and_loc_watch_limits_apply_after_dedup_while_entry_limit_is_pre_dedup() {
    let dedup_ok = r#"{
        "v": 1,
        "subscribe": [
            "time.tick:100", "time.tick:0100", "time.tick:+100",
            "time.tick:200", "time.tick:300", "time.tick:400",
            "loc.watch", "loc.watch:5000", "loc.watch:+5000",
            "loc.watch:6000", "loc.watch:7000", "loc.watch:8000"
        ]
    }"#;
    let parsed = parse_wants(dedup_ok);
    assert!(parsed.is_ok());
    if let Ok(wants) = parsed {
        let tick_count = wants
            .subscribe
            .iter()
            .filter(|s| matches!(s, Subscription::Tick(_)))
            .count();
        let loc_count = wants
            .subscribe
            .iter()
            .filter(|s| matches!(s, Subscription::LocWatch(_)))
            .count();
        assert_eq!(tick_count, MAX_TICK_INTERVALS);
        assert_eq!(loc_count, MAX_LOC_WATCHES);
    }

    let five_ticks =
        r#"{"subscribe":["time.tick:1","time.tick:2","time.tick:3","time.tick:4","time.tick:5"]}"#;
    assert!(parse_wants(five_ticks).is_err());

    let five_locs = r#"{"subscribe":["loc.watch:5000","loc.watch:5001","loc.watch:5002","loc.watch:5003","loc.watch:5004"]}"#;
    assert!(parse_wants(five_locs).is_err());

    let dup_subs_64: Vec<&str> = vec!["\"players\""; MAX_WANTS_ENTRIES];
    let doc_64 = format!("{{\"subscribe\":[{}]}}", dup_subs_64.join(","));
    assert!(parse_wants(&doc_64).is_ok());

    let dup_subs_65: Vec<&str> = vec!["\"players\""; MAX_WANTS_ENTRIES + 1];
    let doc_65 = format!("{{\"subscribe\":[{}]}}", dup_subs_65.join(","));
    assert!(parse_wants(&doc_65).is_err());
}

#[test]
fn section1_requests_preserve_input_order_and_enforce_name_byte_bounds() {
    let ordered = parse_wants(
        r#"{"requests":[{"id":"z-first","cap":"time.now"},{"id":"a-second","cap":"random.u64"},{"id":"m-third","cap":"world.info"}]}"#,
    );
    assert!(ordered.is_ok());
    if let Ok(wants) = ordered {
        let ids: Vec<&str> = wants.requests.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, vec!["z-first", "a-second", "m-third"]);
    }

    let ok_name = "a".repeat(MAX_NAME_BYTES);
    let too_long_name = "a".repeat(MAX_NAME_BYTES + 1);

    let ok_doc = format!(
        "{{\"subscribe\":[\"{ok_name}\"],\"requests\":[{{\"id\":\"{ok_name}\",\"cap\":\"{ok_name}\"}}]}}"
    );
    assert!(parse_wants(&ok_doc).is_ok());

    let bad_id_doc =
        format!("{{\"requests\":[{{\"id\":\"{too_long_name}\",\"cap\":\"time.now\"}}]}}");
    assert!(parse_wants(&bad_id_doc).is_err());

    let bad_cap_doc = format!("{{\"requests\":[{{\"id\":\"r0\",\"cap\":\"{too_long_name}\"}}]}}");
    assert!(parse_wants(&bad_cap_doc).is_err());

    let bad_sub_doc = format!("{{\"subscribe\":[\"{too_long_name}\"]}}");
    assert!(parse_wants(&bad_sub_doc).is_err());

    assert!(parse_wants(r#"{"subscribe":[""]}"#).is_err());
    assert!(parse_wants(r#"{"requests":[{"id":"","cap":"time.now"}]}"#).is_err());
    assert!(parse_wants(r#"{"requests":[{"id":"r0","cap":""}]}"#).is_err());
}

#[test]
fn section1_args_byte_limit_uses_compact_serialization_ignoring_raw_whitespace() {
    let overhead = "{\"k\":\"\"}".len();
    let exact_val = "x".repeat(MAX_ARGS_BYTES - overhead);
    let padding = " ".repeat(256);

    let exact_with_ws = format!(
        "{{\"requests\":[{{\"id\":\"r0\",\"cap\":\"kv.set\",\"args\":{{{padding}\"k\":{padding}\"{exact_val}\"{padding}}}}}]}}"
    );
    assert!(parse_wants(&exact_with_ws).is_ok());

    let over_val = "x".repeat(MAX_ARGS_BYTES - overhead + 1);
    let over_doc = format!(
        "{{\"requests\":[{{\"id\":\"r0\",\"cap\":\"kv.set\",\"args\":{{\"k\":\"{over_val}\"}}}}]}}"
    );
    assert!(parse_wants(&over_doc).is_err());
}
