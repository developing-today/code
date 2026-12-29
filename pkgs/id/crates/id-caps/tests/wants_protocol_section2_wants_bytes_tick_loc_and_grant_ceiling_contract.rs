//! Contract tests for `WANTS_PROTOCOL.md` §2 ("Enforced Limits"):
//! - `MAX_WANTS_BYTES` exact boundary and pre-parse enforcement order
//! - Post-deduplication `MAX_TICK_INTERVALS` and `MAX_LOC_WATCHES` bounds
//! - `validate_grant_names` vs `validate_ceiling_names` wildcard asymmetry and client-provider acceptance
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{
    CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_NAME, MAX_LOC_WATCHES, MAX_TICK_INTERVALS,
    MAX_WANTS_BYTES, MIN_LOC_WATCH_INTERVAL_MS, Subscription, parse_wants, validate_ceiling_names,
    validate_grant_names,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn max_wants_bytes_accepts_exact_limit_and_rejects_oversize_before_json_parse() -> TestResult {
    assert_eq!(MAX_WANTS_BYTES, 65_536);

    let prefix = r#"{"v":1,"subscribe":[],"requests":[]}"#;
    let exact_len = format!(
        "{prefix}{}",
        " ".repeat(MAX_WANTS_BYTES.saturating_sub(prefix.len()))
    );
    assert_eq!(exact_len.len(), MAX_WANTS_BYTES);
    let parsed = parse_wants(&exact_len)?;
    assert!(parsed.subscribe.is_empty());
    assert!(parsed.requests.is_empty());

    // Oversize check runs before JSON parsing, so even malformed JSON fails with the byte-limit error.
    let oversize_non_json = "{".repeat(MAX_WANTS_BYTES + 1);
    let Err(err) = parse_wants(&oversize_non_json) else {
        return Err("expected oversize non-JSON document to fail".into());
    };
    let msg = err.to_string();
    assert!(
        msg.contains(&format!("wants exceeds {MAX_WANTS_BYTES} bytes")),
        "expected pre-parse byte-limit diagnostic, got: {msg}"
    );
    assert!(
        !msg.contains("wants is not JSON"),
        "byte limit must run before JSON parsing, got: {msg}"
    );
    Ok(())
}

#[test]
fn tick_interval_limit_counts_post_dedup_valid_ticks_only() -> TestResult {
    assert_eq!(MAX_TICK_INTERVALS, 4);

    // Duplicates collapse in the BTreeSet, and invalid tick specs (`time.tick:0`) parse as
    // `Subscription::Unknown` rather than `Subscription::Tick`, so 4 distinct valid ticks pass.
    let at_limit = r#"{
        "v": 1,
        "subscribe": [
            "time.tick:100",
            "time.tick:100",
            "time.tick:200",
            "time.tick:300",
            "time.tick:400",
            "time.tick:0"
        ]
    }"#;
    let parsed = parse_wants(at_limit)?;
    let tick_count = parsed
        .subscribe
        .iter()
        .filter(|sub| matches!(sub, Subscription::Tick(_)))
        .count();
    assert_eq!(tick_count, MAX_TICK_INTERVALS);
    assert!(
        parsed
            .subscribe
            .contains(&Subscription::Unknown("time.tick:0".to_owned()))
    );

    let over_limit = r#"{
        "v": 1,
        "subscribe": [
            "time.tick:100",
            "time.tick:200",
            "time.tick:300",
            "time.tick:400",
            "time.tick:500"
        ]
    }"#;
    let Err(err) = parse_wants(over_limit) else {
        return Err("expected 5 distinct tick intervals to fail".into());
    };
    let msg = err.to_string();
    assert!(
        msg.contains(&format!("at most {MAX_TICK_INTERVALS} tick intervals")),
        "unexpected tick cap diagnostic: {msg}"
    );
    Ok(())
}

#[test]
fn loc_watch_limit_dedups_bare_default_and_excludes_below_floor_specs() -> TestResult {
    assert_eq!(MAX_LOC_WATCHES, 4);
    assert_eq!(MIN_LOC_WATCH_INTERVAL_MS, 5_000);

    // Bare `"loc.watch"` normalizes to `LocWatch(MIN_LOC_WATCH_INTERVAL_MS)` and deduplicates with
    // `"loc.watch:5000"`, while `"loc.watch:4999"` falls below the floor and becomes `Unknown`.
    let at_limit = r#"{
        "v": 1,
        "subscribe": [
            "loc.watch",
            "loc.watch:5000",
            "loc.watch:10000",
            "loc.watch:15000",
            "loc.watch:20000",
            "loc.watch:4999"
        ]
    }"#;
    let parsed = parse_wants(at_limit)?;
    let watch_count = parsed
        .subscribe
        .iter()
        .filter(|sub| matches!(sub, Subscription::LocWatch(_)))
        .count();
    assert_eq!(watch_count, MAX_LOC_WATCHES);
    assert!(
        parsed
            .subscribe
            .contains(&Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS))
    );
    assert!(
        parsed
            .subscribe
            .contains(&Subscription::Unknown("loc.watch:4999".to_owned()))
    );

    let over_limit = r#"{
        "v": 1,
        "subscribe": [
            "loc.watch:5000",
            "loc.watch:10000",
            "loc.watch:15000",
            "loc.watch:20000",
            "loc.watch:25000"
        ]
    }"#;
    let Err(err) = parse_wants(over_limit) else {
        return Err("expected 5 distinct loc.watch intervals to fail".into());
    };
    let msg = err.to_string();
    assert!(
        msg.contains(&format!("at most {MAX_LOC_WATCHES} location watches")),
        "unexpected loc.watch cap diagnostic: {msg}"
    );
    Ok(())
}

#[test]
fn grant_and_ceiling_validators_enforce_wildcard_asymmetry_and_accept_client_providers()
-> TestResult {
    let client_and_server = vec![
        "time.now".to_owned(),
        CLIENT_FILE_READ_NAME.to_owned(),
        CLIENT_NOTIFY_NAME.to_owned(),
    ];
    validate_grant_names(&client_and_server)?;
    validate_ceiling_names(&client_and_server)?;

    let with_wildcard = vec!["*".to_owned(), CLIENT_NOTIFY_NAME.to_owned()];
    validate_grant_names(&with_wildcard)?;

    let Err(ceiling_wildcard_err) = validate_ceiling_names(&with_wildcard) else {
        return Err("expected validate_ceiling_names to reject `*`".into());
    };
    assert!(
        ceiling_wildcard_err
            .to_string()
            .contains("a capability ceiling lists names; `*` only grants"),
        "unexpected wildcard ceiling diagnostic: {ceiling_wildcard_err}"
    );

    let unknown = vec!["time.now".to_owned(), "no.such.cap".to_owned()];
    let Err(grant_unknown_err) = validate_grant_names(&unknown) else {
        return Err("expected validate_grant_names to reject unknown capability".into());
    };
    assert!(
        grant_unknown_err
            .to_string()
            .contains(r#"unknown capability "no.such.cap""#),
        "unexpected unknown grant diagnostic: {grant_unknown_err}"
    );

    let Err(ceiling_unknown_err) = validate_ceiling_names(&unknown) else {
        return Err("expected validate_ceiling_names to reject unknown capability".into());
    };
    assert!(
        ceiling_unknown_err
            .to_string()
            .contains(r#"unknown capability "no.such.cap""#),
        "unexpected unknown ceiling diagnostic: {ceiling_unknown_err}"
    );
    Ok(())
}
