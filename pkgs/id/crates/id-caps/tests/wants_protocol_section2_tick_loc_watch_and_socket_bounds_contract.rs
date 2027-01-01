//! Contract tests locking Section 2 (`Enforced Limits`, lines 86-168) of
//! `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md` against `id_caps::world_caps`,
//! `id_caps::http_request`, and `id_caps::ws_connect`:
//! - `MAX_TICK_INTERVALS` and `MAX_LOC_WATCHES` parse-time enforcement in
//!   `parse_wants`
//! - `MIN_LOC_WATCH_INTERVAL_MS` floor enforcement in
//!   `parse_loc_watch_interval_ms` and `Subscription::parse`
//! - `http.request`, `ws.*`, and `net.*` capability string constants and
//!   cross-limit ordering invariants documented in Section 2.2.

use id_caps::http_request::{
    HTTP_REQUEST_CAP, MAX_HOST_HEADER_BINDINGS, MAX_HTTP_REQUEST_BODY_BYTES,
    MAX_HTTP_REQUEST_HEADER_VALUE_BYTES, MAX_HTTP_REQUEST_HEADERS, MAX_HTTP_REQUEST_RESPONSE_BYTES,
    MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES, MAX_HTTP_RESPONSE_HEADERS, MAX_SECRET_NAME_BYTES,
};
use id_caps::world_caps::{
    CLIENT_PROVIDER_NAMESPACE, MAX_ARGS_BYTES, MAX_HTTP_FETCH_RESPONSE_BYTES, MAX_LOC_WATCHES,
    MAX_TICK_INTERVALS, MIN_LOC_WATCH_INTERVAL_MS, Subscription, UNKNOWN_CAP_USAGE_KEY,
    parse_loc_watch_interval_ms, parse_wants,
};
use id_caps::ws_connect::{
    DEFAULT_WS_CLIENT_MESSAGE_BYTES, DEFAULT_WS_IDLE_TIMEOUT_MS, MAX_NET_READ_CHUNK_BYTES,
    MAX_NET_SEND_BYTES, MAX_OUTBOUND_SOCKETS_PER_WORLD, MAX_WS_CLIENT_MESSAGE_BYTES,
    MAX_WS_CONNECT_PROTOCOLS, MAX_WS_IDLE_TIMEOUT_MS, MAX_WS_PROTOCOL_BYTES,
    MIN_WS_IDLE_TIMEOUT_MS, NET_CLOSE_CAP, NET_SEND_CAP, WS_CLOSE_CAP, WS_CONNECT_CAP, WS_SEND_CAP,
};

#[test]
fn section2_tick_interval_limit_is_enforced_at_parse_time() {
    assert_eq!(MAX_TICK_INTERVALS, 4);

    let at_cap =
        r#"{"subscribe":["time.tick:1000","time.tick:2000","time.tick:3000","time.tick:4000"]}"#;
    let parsed = parse_wants(at_cap);
    assert!(
        parsed.is_ok(),
        "exactly MAX_TICK_INTERVALS ticks must parse"
    );
    if let Ok(wants) = parsed {
        assert_eq!(wants.subscribe.len(), MAX_TICK_INTERVALS);
        assert!(wants.subscribe.contains(&Subscription::Tick(1000)));
        assert!(wants.subscribe.contains(&Subscription::Tick(4000)));
    }

    let over_cap = r#"{"subscribe":["time.tick:1000","time.tick:2000","time.tick:3000","time.tick:4000","time.tick:5000"]}"#;
    assert!(
        parse_wants(over_cap).is_err(),
        "more than MAX_TICK_INTERVALS distinct ticks must be rejected"
    );
}

#[test]
fn section2_loc_watch_count_and_interval_floor_are_enforced() {
    assert_eq!(MAX_LOC_WATCHES, 4);
    assert_eq!(MIN_LOC_WATCH_INTERVAL_MS, 5_000);

    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch"),
        Ok(MIN_LOC_WATCH_INTERVAL_MS)
    );
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch:5000"),
        Ok(MIN_LOC_WATCH_INTERVAL_MS)
    );
    assert_eq!(parse_loc_watch_interval_ms("loc.watch:15000"), Ok(15_000));

    let below_floor = parse_loc_watch_interval_ms("loc.watch:4999");
    assert!(below_floor.is_err());
    if let Err(err) = below_floor {
        assert_eq!(err.code(), "bad_args");
        assert_eq!(
            err.reason().map(String::as_str),
            Some("loc.watch interval below the floor")
        );
    }

    assert_eq!(
        Subscription::parse("loc.watch"),
        Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS)
    );
    assert_eq!(
        Subscription::parse("loc.watch:4999"),
        Subscription::Unknown(String::from("loc.watch:4999"))
    );

    let at_cap =
        r#"{"subscribe":["loc.watch","loc.watch:6000","loc.watch:7000","loc.watch:8000"]}"#;
    let parsed = parse_wants(at_cap);
    assert!(parsed.is_ok(), "exactly MAX_LOC_WATCHES entries must parse");
    if let Ok(wants) = parsed {
        assert_eq!(wants.subscribe.len(), MAX_LOC_WATCHES);
    }

    let over_cap = r#"{"subscribe":["loc.watch","loc.watch:6000","loc.watch:7000","loc.watch:8000","loc.watch:9000"]}"#;
    assert!(
        parse_wants(over_cap).is_err(),
        "more than MAX_LOC_WATCHES distinct watches must be rejected"
    );
}

#[test]
fn section2_protocol_strings_and_socket_http_ordering_invariants_hold() {
    assert_eq!(UNKNOWN_CAP_USAGE_KEY, "<unknown>");
    assert_eq!(CLIENT_PROVIDER_NAMESPACE, "client.");

    assert_eq!(HTTP_REQUEST_CAP, "http.request");
    assert_eq!(WS_CONNECT_CAP, "ws.connect");
    assert_eq!(WS_SEND_CAP, "ws.send");
    assert_eq!(WS_CLOSE_CAP, "ws.close");
    assert_eq!(NET_SEND_CAP, "net.send");
    assert_eq!(NET_CLOSE_CAP, "net.close");

    assert_eq!(MAX_HTTP_REQUEST_BODY_BYTES, MAX_ARGS_BYTES / 2);
    assert_eq!(
        MAX_HTTP_REQUEST_RESPONSE_BYTES,
        MAX_HTTP_FETCH_RESPONSE_BYTES
    );
    assert_eq!(MAX_HOST_HEADER_BINDINGS, 64);
    assert_eq!(MAX_SECRET_NAME_BYTES, 64);
    assert_eq!(MAX_WS_CONNECT_PROTOCOLS, 8);
    assert_eq!(MAX_WS_PROTOCOL_BYTES, 64);
    assert_eq!(MAX_OUTBOUND_SOCKETS_PER_WORLD, 8);

    const {
        assert!(MAX_HTTP_REQUEST_HEADERS < MAX_HTTP_RESPONSE_HEADERS);
        assert!(MAX_HTTP_REQUEST_HEADER_VALUE_BYTES < MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES);
        assert!(MIN_WS_IDLE_TIMEOUT_MS < DEFAULT_WS_IDLE_TIMEOUT_MS);
        assert!(DEFAULT_WS_IDLE_TIMEOUT_MS < MAX_WS_IDLE_TIMEOUT_MS);
        assert!(DEFAULT_WS_CLIENT_MESSAGE_BYTES < MAX_WS_CLIENT_MESSAGE_BYTES);
        assert!(MAX_NET_READ_CHUNK_BYTES < MAX_NET_SEND_BYTES);
    }
}
