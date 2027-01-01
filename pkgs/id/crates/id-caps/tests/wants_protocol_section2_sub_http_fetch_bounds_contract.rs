//! Contract tests pinning `WANTS_PROTOCOL.md` Section 2 (`## 2. Enforced Limits`)
//! `http.fetch` URL/source entry exact `MAX_HTTP_FETCH_URL_BYTES` (`2048`)
//! boundaries, `Subscription::parse`/`cap`/`spec` normalization with
//! `MIN_LOC_WATCH_INTERVAL_MS` (`5000`), `MAX_LOC_WATCHES` (`4`), and
//! `MAX_TICK_INTERVALS` (`4`) deduplication, and `http.fetch` / `notify`
//! Section 2.2 rate-limit constants.

use id_caps::world_caps::{
    HTTP_FETCH_RATE_WINDOW_MS, MAX_HTTP_FETCH_BURST, MAX_HTTP_FETCH_REDIRECTS,
    MAX_HTTP_FETCH_RESPONSE_BYTES, MAX_HTTP_FETCH_TIMEOUT_MS, MAX_HTTP_FETCH_URL_BYTES,
    MAX_LOC_WATCHES, MAX_NOTIFY_BURST, MAX_TICK_INTERVALS, MIN_LOC_WATCH_INTERVAL_MS,
    NOTIFY_RATE_WINDOW_MS, Subscription, parse_wants, validate_http_fetch_entry,
    validate_http_fetch_url,
};

#[test]
fn section_2_2_validate_http_fetch_url_and_entry_enforce_exact_2048_byte_limit()
-> Result<(), String> {
    assert_eq!(MAX_HTTP_FETCH_URL_BYTES, 2048);

    // Exact MAX_HTTP_FETCH_URL_BYTES URL succeeds and returns normalized host.
    let prefix = "https://Example.COM/";
    let exact_url = format!(
        "{prefix}{}",
        "a".repeat(MAX_HTTP_FETCH_URL_BYTES - prefix.len())
    );
    assert_eq!(exact_url.len(), MAX_HTTP_FETCH_URL_BYTES);
    let host = validate_http_fetch_url(&exact_url).map_err(|err| err.to_string())?;
    assert_eq!(host, "example.com");

    // 2049 bytes and empty URL fail with the exact byte-limit diagnostic.
    let over_url = format!("{exact_url}b");
    assert_eq!(over_url.len(), MAX_HTTP_FETCH_URL_BYTES + 1);
    for bad in ["", over_url.as_str()] {
        let err = match validate_http_fetch_url(bad) {
            Ok(_) => return Err(format!("expected url len={} to fail", bad.len())),
            Err(err) => err.to_string(),
        };
        assert!(
            err.contains("http fetch url must be 1 to 2048 bytes"),
            "unexpected error: {err}"
        );
    }

    // Non-http(s) scheme and embedded credentials are rejected.
    let ftp_err = match validate_http_fetch_url("ftp://example.com/file") {
        Ok(_) => return Err("expected ftp scheme to fail".to_owned()),
        Err(err) => err.to_string(),
    };
    assert!(
        ftp_err.contains("http or https"),
        "unexpected error: {ftp_err}"
    );

    let cred_err = match validate_http_fetch_url("https://user:pass@example.com/") {
        Ok(_) => return Err("expected credentials url to fail".to_owned()),
        Err(err) => err.to_string(),
    };
    assert!(
        cred_err.contains("must not carry credentials"),
        "unexpected error: {cred_err}"
    );

    // validate_http_fetch_entry enforces the exact same 1..=2048 byte bound.
    let exact_entry = "a".repeat(MAX_HTTP_FETCH_URL_BYTES);
    validate_http_fetch_entry(&exact_entry).map_err(|err| err.to_string())?;
    let over_entry = "a".repeat(MAX_HTTP_FETCH_URL_BYTES + 1);
    for bad in ["", over_entry.as_str()] {
        let err = match validate_http_fetch_entry(bad) {
            Ok(_) => return Err(format!("expected entry len={} to fail", bad.len())),
            Err(err) => err.to_string(),
        };
        assert!(
            err.contains("http fetch source entry must be 1 to 2048 bytes"),
            "unexpected error: {err}"
        );
    }
    assert!(validate_http_fetch_entry("https://example.com").is_err());
    assert!(validate_http_fetch_entry("*.example.com").is_err());
    assert!(validate_http_fetch_entry("example.com ").is_err());

    Ok(())
}

#[test]
fn section_2_1_subscription_parse_normalizes_loc_watch_floor_and_deduplicates_bounds()
-> Result<(), String> {
    assert_eq!(MIN_LOC_WATCH_INTERVAL_MS, 5_000);
    assert_eq!(MAX_LOC_WATCHES, 4);
    assert_eq!(MAX_TICK_INTERVALS, 4);

    // Bare "loc.watch" normalizes to LocWatch(MIN_LOC_WATCH_INTERVAL_MS).
    let bare = Subscription::parse("loc.watch");
    assert_eq!(bare, Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS));
    assert_eq!(bare.cap(), "loc.watch");
    assert_eq!(bare.spec(), "loc.watch:5000");

    // Below-floor loc.watch and zero-interval time.tick fall back to Unknown.
    let below_floor = Subscription::parse("loc.watch:4999");
    assert_eq!(
        below_floor,
        Subscription::Unknown("loc.watch:4999".to_owned())
    );
    assert_eq!(below_floor.cap(), "loc.watch:4999");
    assert_eq!(below_floor.spec(), "loc.watch:4999");

    let zero_tick = Subscription::parse("time.tick:0");
    assert_eq!(zero_tick, Subscription::Unknown("time.tick:0".to_owned()));
    let min_tick = Subscription::parse("time.tick:1");
    assert_eq!(min_tick, Subscription::Tick(1));
    assert_eq!(min_tick.cap(), "time.tick");
    assert_eq!(min_tick.spec(), "time.tick:1");

    // "loc.watch" and "loc.watch:5000" deduplicate to one LocWatch(5000), so 5 raw specs
    // representing 4 distinct watches plus an invalid below-floor spec still pass MAX_LOC_WATCHES.
    let ok_doc = r#"{
        "subscribe": [
            "loc.watch",
            "loc.watch:5000",
            "loc.watch:6000",
            "loc.watch:7000",
            "loc.watch:8000",
            "loc.watch:4999"
        ]
    }"#;
    let parsed = parse_wants(ok_doc).map_err(|err| err.to_string())?;
    assert_eq!(parsed.subscribe.len(), 5);
    let caps = parsed.caps();
    assert!(caps.contains("loc.watch"));
    assert!(caps.contains("loc.watch:4999"));

    // Adding a 5th distinct valid watch exceeds MAX_LOC_WATCHES (4).
    let over_doc = r#"{
        "subscribe": [
            "loc.watch",
            "loc.watch:6000",
            "loc.watch:7000",
            "loc.watch:8000",
            "loc.watch:9000"
        ]
    }"#;
    let over_err = match parse_wants(over_doc) {
        Ok(_) => return Err("expected 5 distinct loc.watch specs to fail".to_owned()),
        Err(err) => err.to_string(),
    };
    assert!(
        over_err.contains("at most 4 location watches"),
        "unexpected error: {over_err}"
    );

    Ok(())
}

#[test]
fn section_2_2_http_fetch_and_notify_rate_limit_constants_are_pinned() {
    assert_eq!(MAX_HTTP_FETCH_URL_BYTES, 2048);
    assert_eq!(MAX_HTTP_FETCH_RESPONSE_BYTES, 32_768);
    assert_eq!(MAX_HTTP_FETCH_REDIRECTS, 3);
    assert_eq!(MAX_HTTP_FETCH_TIMEOUT_MS, 10_000);
    assert_eq!(MAX_HTTP_FETCH_BURST, 10);
    assert_eq!(HTTP_FETCH_RATE_WINDOW_MS, 60_000);
    assert_eq!(MAX_NOTIFY_BURST, 5);
    assert_eq!(NOTIFY_RATE_WINDOW_MS, 60_000);
}
