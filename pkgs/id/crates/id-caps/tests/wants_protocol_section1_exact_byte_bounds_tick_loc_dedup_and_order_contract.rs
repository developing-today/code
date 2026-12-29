//! Contract tests for `WANTS_PROTOCOL.md` Section 1 (`## 1. Document Schema (\`parse_wants\`)`).
//!
//! Pins the exact byte boundaries (`MAX_WANTS_BYTES`, `MAX_NAME_BYTES`),
//! independent per-array `MAX_WANTS_ENTRIES` caps, post-deduplication
//! `MAX_TICK_INTERVALS` and `MAX_LOC_WATCHES` counting with leading-zero/`+`
//! canonicalization and `Subscription::Unknown` fallbacks (`time.tick:0`,
//! `loc.watch:4999`), request order preservation, duplicate `request.id`
//! rejection, and `Wants::caps()` union semantics.

use std::collections::BTreeSet;

use anyhow::{Result, bail, ensure};
use id_caps::world_caps::{
    MAX_LOC_WATCHES, MAX_NAME_BYTES, MAX_TICK_INTERVALS, MAX_WANTS_BYTES, MAX_WANTS_ENTRIES,
    MIN_LOC_WATCH_INTERVAL_MS, Request, Subscription, WANTS_VERSION, parse_wants,
};

#[test]
fn parse_wants_accepts_exact_max_wants_bytes_and_rejects_one_byte_over() -> Result<()> {
    let prefix = format!(r#"{{"v":{WANTS_VERSION},"subscribe":["players"],"requests":[]}}"#);
    ensure!(
        prefix.len() < MAX_WANTS_BYTES,
        "base document must be smaller than MAX_WANTS_BYTES"
    );
    let pad = " ".repeat(MAX_WANTS_BYTES - prefix.len());
    let exact = format!("{prefix}{pad}");
    assert_eq!(exact.len(), MAX_WANTS_BYTES);

    let wants = parse_wants(&exact)?;
    assert_eq!(wants.subscribe.len(), 1);
    assert!(wants.subscribe.contains(&Subscription::Players));
    assert!(wants.requests.is_empty());

    let over = format!("{exact} ");
    assert_eq!(over.len(), MAX_WANTS_BYTES + 1);
    let err = match parse_wants(&over) {
        Ok(_) => bail!("expected document exceeding MAX_WANTS_BYTES to fail"),
        Err(err) => err,
    };
    let msg = format!("{err:#}");
    assert!(
        msg.contains(&format!("wants exceeds {MAX_WANTS_BYTES} bytes")),
        "unexpected error message: {msg}"
    );
    Ok(())
}

#[test]
fn parse_wants_enforces_exact_max_name_bytes_for_subscribe_id_and_cap() -> Result<()> {
    let exact_spec = "s".repeat(MAX_NAME_BYTES);
    let exact_id = "i".repeat(MAX_NAME_BYTES);
    let exact_cap = "c".repeat(MAX_NAME_BYTES);
    let valid_doc = serde_json::json!({
        "v": WANTS_VERSION,
        "subscribe": [exact_spec],
        "requests": [
            { "id": exact_id, "cap": exact_cap }
        ]
    });
    let wants = parse_wants(&serde_json::to_string(&valid_doc)?)?;
    assert!(
        wants
            .subscribe
            .contains(&Subscription::Unknown(exact_spec.clone()))
    );
    assert_eq!(wants.requests.len(), 1);
    assert_eq!(
        wants.requests[0],
        Request {
            id: exact_id.clone(),
            cap: exact_cap.clone(),
            args: serde_json::Value::Null,
        }
    );

    let over_name = "x".repeat(MAX_NAME_BYTES + 1);

    let over_sub_doc = serde_json::json!({
        "v": WANTS_VERSION,
        "subscribe": [over_name]
    });
    assert!(parse_wants(&serde_json::to_string(&over_sub_doc)?).is_err());

    let over_id_doc = serde_json::json!({
        "v": WANTS_VERSION,
        "requests": [{ "id": over_name, "cap": "ok.cap" }]
    });
    assert!(parse_wants(&serde_json::to_string(&over_id_doc)?).is_err());

    let over_cap_doc = serde_json::json!({
        "v": WANTS_VERSION,
        "requests": [{ "id": "ok-id", "cap": over_name }]
    });
    assert!(parse_wants(&serde_json::to_string(&over_cap_doc)?).is_err());

    Ok(())
}

#[test]
fn parse_wants_enforces_max_wants_entries_independently_per_array() -> Result<()> {
    let mut subs = Vec::with_capacity(MAX_WANTS_ENTRIES);
    subs.push("players".to_owned());
    for idx in 1..MAX_WANTS_ENTRIES {
        subs.push(format!("custom.sub.{idx:02}"));
    }

    let mut reqs = Vec::with_capacity(MAX_WANTS_ENTRIES);
    for idx in 0..MAX_WANTS_ENTRIES {
        reqs.push(serde_json::json!({
            "id": format!("req-{idx:02}"),
            "cap": "world.read"
        }));
    }

    let both_max_doc = serde_json::json!({
        "v": WANTS_VERSION,
        "subscribe": subs,
        "requests": reqs
    });
    let wants = parse_wants(&serde_json::to_string(&both_max_doc)?)?;
    assert_eq!(wants.subscribe.len(), MAX_WANTS_ENTRIES);
    assert_eq!(wants.requests.len(), MAX_WANTS_ENTRIES);

    let mut subs_over = subs;
    subs_over.push("custom.sub.overflow".to_owned());
    let subs_over_doc = serde_json::json!({
        "v": WANTS_VERSION,
        "subscribe": subs_over
    });
    assert!(parse_wants(&serde_json::to_string(&subs_over_doc)?).is_err());

    let mut reqs_over = reqs;
    reqs_over.push(serde_json::json!({
        "id": "req-overflow",
        "cap": "world.read"
    }));
    let reqs_over_doc = serde_json::json!({
        "v": WANTS_VERSION,
        "requests": reqs_over
    });
    assert!(parse_wants(&serde_json::to_string(&reqs_over_doc)?).is_err());

    Ok(())
}

#[test]
fn parse_wants_counts_tick_and_loc_watch_post_dedup_and_excludes_unknown_fallbacks() -> Result<()> {
    let floor = MIN_LOC_WATCH_INTERVAL_MS;
    let below_floor = floor - 1;
    let doc = serde_json::json!({
        "v": WANTS_VERSION,
        "subscribe": [
            "time.tick:1000",
            "time.tick:01000",
            "time.tick:+1000",
            "time.tick:2000",
            "time.tick:3000",
            "time.tick:4000",
            "time.tick:0",
            "loc.watch",
            format!("loc.watch:{floor}"),
            format!("loc.watch:0{floor}"),
            format!("loc.watch:+{floor}"),
            format!("loc.watch:{}", floor + 1_000),
            format!("loc.watch:{}", floor + 2_000),
            format!("loc.watch:{}", floor + 3_000),
            format!("loc.watch:{below_floor}")
        ]
    });
    let wants = parse_wants(&serde_json::to_string(&doc)?)?;

    let tick_count = wants
        .subscribe
        .iter()
        .filter(|sub| matches!(sub, Subscription::Tick(_)))
        .count();
    let loc_count = wants
        .subscribe
        .iter()
        .filter(|sub| matches!(sub, Subscription::LocWatch(_)))
        .count();
    assert_eq!(tick_count, MAX_TICK_INTERVALS);
    assert_eq!(loc_count, MAX_LOC_WATCHES);
    assert!(
        wants
            .subscribe
            .contains(&Subscription::Unknown("time.tick:0".to_owned()))
    );
    assert!(
        wants
            .subscribe
            .contains(&Subscription::Unknown(format!("loc.watch:{below_floor}")))
    );

    let tick_over_doc = serde_json::json!({
        "v": WANTS_VERSION,
        "subscribe": [
            "time.tick:1000",
            "time.tick:2000",
            "time.tick:3000",
            "time.tick:4000",
            "time.tick:5000"
        ]
    });
    let tick_err = match parse_wants(&serde_json::to_string(&tick_over_doc)?) {
        Ok(_) => bail!("expected 5 distinct tick intervals to fail"),
        Err(err) => err,
    };
    assert!(
        format!("{tick_err:#}").contains(&format!("at most {MAX_TICK_INTERVALS} tick intervals"))
    );

    let loc_over_doc = serde_json::json!({
        "v": WANTS_VERSION,
        "subscribe": [
            "loc.watch",
            format!("loc.watch:{}", floor + 1_000),
            format!("loc.watch:{}", floor + 2_000),
            format!("loc.watch:{}", floor + 3_000),
            format!("loc.watch:{}", floor + 4_000)
        ]
    });
    let loc_err = match parse_wants(&serde_json::to_string(&loc_over_doc)?) {
        Ok(_) => bail!("expected 5 distinct loc.watch intervals to fail"),
        Err(err) => err,
    };
    assert!(
        format!("{loc_err:#}").contains(&format!("at most {MAX_LOC_WATCHES} location watches"))
    );

    Ok(())
}

#[test]
fn parse_wants_preserves_request_order_rejects_duplicate_ids_and_unions_caps() -> Result<()> {
    let doc = serde_json::json!({
        "v": WANTS_VERSION,
        "subscribe": [
            "custom.alpha",
            "loc.watch",
            "time.tick:250",
            "players",
            "players"
        ],
        "requests": [
            { "id": "z-first", "cap": "records.read", "args": { "limit": 5 } },
            { "id": "m-second", "cap": "world.info" },
            { "id": "a-third", "cap": "records.read", "args": null }
        ]
    });
    let wants = parse_wants(&serde_json::to_string(&doc)?)?;

    let ordered_ids: Vec<&str> = wants.requests.iter().map(|req| req.id.as_str()).collect();
    assert_eq!(ordered_ids, vec!["z-first", "m-second", "a-third"]);
    assert_eq!(wants.requests[1].args, serde_json::Value::Null);
    assert_eq!(wants.requests[2].args, serde_json::Value::Null);

    let ordered_specs: Vec<String> = wants.subscribe.iter().map(Subscription::spec).collect();
    assert_eq!(
        ordered_specs,
        vec![
            "players".to_owned(),
            "time.tick:250".to_owned(),
            format!("loc.watch:{MIN_LOC_WATCH_INTERVAL_MS}"),
            "custom.alpha".to_owned(),
        ]
    );

    let expected_caps: BTreeSet<String> = [
        "players",
        "time.tick",
        "loc.watch",
        "custom.alpha",
        "records.read",
        "world.info",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert_eq!(wants.caps(), expected_caps);

    let dup_id_doc = serde_json::json!({
        "v": WANTS_VERSION,
        "requests": [
            { "id": "dup-1", "cap": "world.info" },
            { "id": "dup-1", "cap": "records.read" }
        ]
    });
    let dup_err = match parse_wants(&serde_json::to_string(&dup_id_doc)?) {
        Ok(_) => bail!("expected duplicate request id to fail"),
        Err(err) => err,
    };
    assert!(format!("{dup_err:#}").contains("duplicate request id"));

    Ok(())
}
