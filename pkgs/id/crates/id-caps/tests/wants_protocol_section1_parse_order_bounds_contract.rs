//! Contract tests pinning `WANTS_PROTOCOL.md` §1 (`parse_wants` validation
//! ordering, pre-dedup vs post-dedup limits, compact `MAX_ARGS_BYTES` sizing,
//! request ordering / `args` normalization, and `Subscription` `u64::MAX` /
//! overflow / `BTreeSet` ordering) against `id_caps::world_caps`.

use std::error::Error;

use id_caps::world_caps::{
    MAX_ARGS_BYTES, MAX_LOC_WATCHES, MAX_TICK_INTERVALS, MAX_WANTS_BYTES, MAX_WANTS_ENTRIES,
    MIN_LOC_WATCH_INTERVAL_MS, Request, Subscription, WANTS_VERSION, parse_wants,
};

#[test]
fn max_wants_bytes_is_checked_before_json_parsing_and_accepts_exact_ceiling()
-> Result<(), Box<dyn Error>> {
    assert_eq!(WANTS_VERSION, 1);
    assert_eq!(MAX_WANTS_BYTES, 65_536);

    // Malformed JSON exceeding MAX_WANTS_BYTES fails the byte-length guard
    // before JSON parsing runs.
    let oversized_malformed = "{".repeat(MAX_WANTS_BYTES + 1);
    let err = match parse_wants(&oversized_malformed) {
        Ok(_) => return Err("expected oversized malformed wants to fail".into()),
        Err(err) => err,
    };
    assert!(
        format!("{err}").contains("wants exceeds"),
        "expected size guard error before JSON parse, got: {err}"
    );

    // Duplicate-key JSON exceeding MAX_WANTS_BYTES also fails the size guard first.
    let dup_prefix = r#"{"v":1,"v":1}"#;
    let oversized_dup = format!(
        "{dup_prefix}{}",
        " ".repeat(MAX_WANTS_BYTES + 1 - dup_prefix.len())
    );
    assert_eq!(oversized_dup.len(), MAX_WANTS_BYTES + 1);
    let err = match parse_wants(&oversized_dup) {
        Ok(_) => return Err("expected oversized duplicate-key wants to fail".into()),
        Err(err) => err,
    };
    assert!(
        format!("{err}").contains("wants exceeds"),
        "expected size guard error before duplicate-key check, got: {err}"
    );

    // Valid JSON padded to exact MAX_WANTS_BYTES succeeds.
    let valid_prefix = r#"{"v":1}"#;
    let exact_doc = format!(
        "{valid_prefix}{}",
        " ".repeat(MAX_WANTS_BYTES - valid_prefix.len())
    );
    assert_eq!(exact_doc.len(), MAX_WANTS_BYTES);
    let wants = parse_wants(&exact_doc)?;
    assert!(wants.subscribe.is_empty());
    assert!(wants.requests.is_empty());
    Ok(())
}

#[test]
fn max_wants_entries_enforced_pre_dedup_on_subscribe_and_independently_on_requests()
-> Result<(), Box<dyn Error>> {
    assert_eq!(MAX_WANTS_ENTRIES, 64);

    // 65 identical "players" entries fail MAX_WANTS_ENTRIES before BTreeSet dedup.
    let over_subs = vec!["players"; MAX_WANTS_ENTRIES + 1];
    let over_subs_doc = serde_json::to_string(&serde_json::json!({
        "v": WANTS_VERSION,
        "subscribe": over_subs,
    }))?;
    let err = match parse_wants(&over_subs_doc) {
        Ok(_) => return Err("expected 65 duplicate subscribe entries to fail".into()),
        Err(err) => err,
    };
    assert!(
        format!("{err}").contains("more than"),
        "expected entry-count error, got: {err}"
    );

    // 64 subscribe entries AND 64 requests in the same document both succeed
    // because MAX_WANTS_ENTRIES is enforced independently per array.
    let mut subs = Vec::with_capacity(MAX_WANTS_ENTRIES);
    for idx in 0..MAX_WANTS_ENTRIES {
        match idx % 3 {
            0 => subs.push("time.tick:1000"),
            1 => subs.push("time.tick:01000"),
            _ => subs.push("time.tick:+1000"),
        }
    }
    let reqs: Vec<serde_json::Value> = (0..MAX_WANTS_ENTRIES)
        .map(|idx| {
            serde_json::json!({
                "id": format!("r{idx}"),
                "cap": "chat.say",
            })
        })
        .collect();
    let max_both_doc = serde_json::to_string(&serde_json::json!({
        "v": WANTS_VERSION,
        "subscribe": subs,
        "requests": reqs,
    }))?;
    let wants = parse_wants(&max_both_doc)?;
    assert_eq!(wants.subscribe.len(), 1);
    assert!(wants.subscribe.contains(&Subscription::Tick(1_000)));
    assert_eq!(wants.requests.len(), MAX_WANTS_ENTRIES);

    // 65 requests fail MAX_WANTS_ENTRIES.
    let over_reqs: Vec<serde_json::Value> = (0..=MAX_WANTS_ENTRIES)
        .map(|idx| {
            serde_json::json!({
                "id": format!("r{idx}"),
                "cap": "chat.say",
            })
        })
        .collect();
    let over_reqs_doc = serde_json::to_string(&serde_json::json!({
        "v": WANTS_VERSION,
        "requests": over_reqs,
    }))?;
    let err = match parse_wants(&over_reqs_doc) {
        Ok(_) => return Err("expected 65 requests to fail".into()),
        Err(err) => err,
    };
    assert!(
        format!("{err}").contains("more than"),
        "expected request-count error, got: {err}"
    );
    Ok(())
}

#[test]
fn max_args_bytes_measures_compact_serialized_bytes_not_raw_whitespace()
-> Result<(), Box<dyn Error>> {
    assert_eq!(MAX_ARGS_BYTES, 8_192);

    // Raw JSON whitespace inside args exceeding MAX_ARGS_BYTES still passes
    // because parse_wants measures compact serde_json::to_vec(&args).len().
    let whitespace_pad = " ".repeat(MAX_ARGS_BYTES + 512);
    let pretty_doc = format!(
        r#"{{"v":1,"requests":[{{"id":"r0","cap":"chat.say","args":{{{whitespace_pad}"k":"v"}}}}]}}"#
    );
    assert!(pretty_doc.len() <= MAX_WANTS_BYTES);
    let wants = parse_wants(&pretty_doc)?;
    assert_eq!(wants.requests.len(), 1);
    assert_eq!(
        wants.requests.first().map(|req| &req.args),
        Some(&serde_json::json!({"k": "v"}))
    );

    // Exact compact ceiling succeeds; ceiling + 1 fails.
    let overhead = serde_json::to_vec(&serde_json::json!({"a": ""}))?.len();
    let exact_args = serde_json::json!({"a": "x".repeat(MAX_ARGS_BYTES - overhead)});
    assert_eq!(serde_json::to_vec(&exact_args)?.len(), MAX_ARGS_BYTES);
    let exact_doc = serde_json::to_string(&serde_json::json!({
        "v": WANTS_VERSION,
        "requests": [{"id": "r0", "cap": "chat.say", "args": exact_args}],
    }))?;
    let wants = parse_wants(&exact_doc)?;
    assert_eq!(wants.requests.len(), 1);

    let over_args = serde_json::json!({"a": "x".repeat(MAX_ARGS_BYTES - overhead + 1)});
    assert_eq!(serde_json::to_vec(&over_args)?.len(), MAX_ARGS_BYTES + 1);
    let over_doc = serde_json::to_string(&serde_json::json!({
        "v": WANTS_VERSION,
        "requests": [{"id": "r0", "cap": "chat.say", "args": over_args}],
    }))?;
    let err = match parse_wants(&over_doc) {
        Ok(_) => return Err("expected MAX_ARGS_BYTES + 1 args to fail".into()),
        Err(err) => err,
    };
    assert!(
        format!("{err}").contains("request args exceed"),
        "expected args size error, got: {err}"
    );
    Ok(())
}

#[test]
fn request_order_args_normalization_and_duplicate_id_vs_duplicate_cap()
-> Result<(), Box<dyn Error>> {
    let doc = r#"{
        "v": 1,
        "requests": [
            {"id": "z", "cap": "chat.say"},
            {"id": "a", "cap": "chat.say", "args": null},
            {"id": "m", "cap": "chat.say", "args": {}}
        ]
    }"#;
    let wants = parse_wants(doc)?;
    assert_eq!(
        wants.requests,
        vec![
            Request {
                id: "z".to_owned(),
                cap: "chat.say".to_owned(),
                args: serde_json::Value::Null,
            },
            Request {
                id: "a".to_owned(),
                cap: "chat.say".to_owned(),
                args: serde_json::Value::Null,
            },
            Request {
                id: "m".to_owned(),
                cap: "chat.say".to_owned(),
                args: serde_json::json!({}),
            },
        ]
    );

    // Duplicate request ids are rejected even when capabilities differ.
    let dup_id_doc = r#"{
        "v": 1,
        "requests": [
            {"id": "dup", "cap": "chat.say"},
            {"id": "dup", "cap": "time.now"}
        ]
    }"#;
    let err = match parse_wants(dup_id_doc) {
        Ok(_) => return Err("expected duplicate request id across caps to fail".into()),
        Err(err) => err,
    };
    assert!(
        format!("{err}").contains("duplicate request id"),
        "expected duplicate request id error, got: {err}"
    );
    Ok(())
}

#[test]
fn subscription_u64_max_overflow_and_btreeset_canonical_ordering() -> Result<(), Box<dyn Error>> {
    let max_tick_spec = format!("time.tick:{}", u64::MAX);
    let max_tick = Subscription::parse(&max_tick_spec);
    assert_eq!(max_tick, Subscription::Tick(u64::MAX));
    assert_eq!(max_tick.cap(), "time.tick");
    assert_eq!(max_tick.spec(), max_tick_spec);

    let max_loc_spec = format!("loc.watch:{}", u64::MAX);
    let max_loc = Subscription::parse(&max_loc_spec);
    assert_eq!(max_loc, Subscription::LocWatch(u64::MAX));
    assert_eq!(max_loc.cap(), "loc.watch");
    assert_eq!(max_loc.spec(), max_loc_spec);

    // u64::MAX + 1 overflows u64::from_str and falls back to Subscription::Unknown.
    let overflow_tick = "time.tick:18446744073709551616";
    assert_eq!(
        Subscription::parse(overflow_tick),
        Subscription::Unknown(overflow_tick.to_owned())
    );
    let overflow_loc = "loc.watch:18446744073709551616";
    assert_eq!(
        Subscription::parse(overflow_loc),
        Subscription::Unknown(overflow_loc.to_owned())
    );

    // Overflow specs do not consume MAX_TICK_INTERVALS or MAX_LOC_WATCHES slots.
    let mut subs: Vec<String> = vec![overflow_tick.to_owned(), overflow_loc.to_owned()];
    for idx in 0..MAX_TICK_INTERVALS {
        subs.push(format!("time.tick:{}", (idx + 1) * 1_000));
    }
    for idx in 0..MAX_LOC_WATCHES {
        let interval = MIN_LOC_WATCH_INTERVAL_MS + u64::try_from(idx)? * 1_000;
        subs.push(format!("loc.watch:{interval}"));
    }
    let budget_doc = serde_json::to_string(&serde_json::json!({
        "v": WANTS_VERSION,
        "subscribe": subs,
    }))?;
    let wants = parse_wants(&budget_doc)?;
    assert_eq!(
        wants.subscribe.len(),
        2 + MAX_TICK_INTERVALS + MAX_LOC_WATCHES
    );

    // BTreeSet<Subscription> preserves deterministic variant ordering:
    // Players < Tick(asc) < LocWatch(asc) < Unknown(lex).
    let ordering_doc = r#"{
        "v": 1,
        "subscribe": [
            "unknown.z",
            "loc.watch:10000",
            "time.tick:2000",
            "unknown.a",
            "loc.watch",
            "time.tick:0500",
            "players"
        ]
    }"#;
    let ordered = parse_wants(ordering_doc)?;
    let actual: Vec<Subscription> = ordered.subscribe.into_iter().collect();
    assert_eq!(
        actual,
        vec![
            Subscription::Players,
            Subscription::Tick(500),
            Subscription::Tick(2_000),
            Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS),
            Subscription::LocWatch(10_000),
            Subscription::Unknown("unknown.a".to_owned()),
            Subscription::Unknown("unknown.z".to_owned()),
        ]
    );
    Ok(())
}
