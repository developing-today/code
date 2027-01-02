//! Contract tests binding `WANTS_PROTOCOL.md` to `id_caps::world_caps`.
//!
//! Oracle: `id_caps::world_caps` constants, `CapError`, `parse_wants`,
//! `CapLedger`, `result_event`, `subscription_refused_event`, and
//! `PRODUCTION_CATALOG_ENTRIES` are the source of truth; the protocol doc and
//! wire behavior must agree on every limit, error code, and provider name.

use std::collections::BTreeSet;
use std::error::Error;

use id_caps::world_caps::{
    CapError, CapLedger, Decision, MAX_ARGS_BYTES, MAX_EVENT_BYTES, MAX_LOC_WATCHES,
    MAX_NAME_BYTES, MAX_PENDING_FORMS, MAX_TICK_INTERVALS, MAX_WANTS_BYTES, MAX_WANTS_ENTRIES,
    MIN_LOC_WATCH_INTERVAL_MS, PRODUCTION_CATALOG_ENTRIES, ProviderKind, WANTS_VERSION,
    parse_wants, result_event, subscription_refused_event,
};
use proptest::prelude::*;

const WANTS_PROTOCOL_MD: &str = include_str!("../WANTS_PROTOCOL.md");

#[test]
fn wants_protocol_doc_covers_all_codes_limits_and_catalog_entries() {
    // Oracle: every implemented error code, limit constant/value, and
    // production catalog entry appears in WANTS_PROTOCOL.md.
    let error_codes = [
        (CapError::denied(), "cap_denied"),
        (CapError::unknown(), "unknown_cap"),
        (CapError::bad_args(), "bad_args"),
        (CapError::failed(), "failed"),
        (CapError::actor_denied(), "actor_denied"),
        (CapError::outside_ceiling(), "outside_ceiling"),
        (CapError::result_too_large(), "result_too_large"),
    ];
    for (err, expected) in error_codes {
        assert_eq!(err.code(), expected);
        assert!(
            WANTS_PROTOCOL_MD.contains(expected),
            "WANTS_PROTOCOL.md missing error code {expected}"
        );
    }

    let limits = [
        ("WANTS_VERSION", WANTS_VERSION.to_string()),
        ("MAX_WANTS_BYTES", MAX_WANTS_BYTES.to_string()),
        ("MAX_WANTS_ENTRIES", MAX_WANTS_ENTRIES.to_string()),
        ("MAX_NAME_BYTES", MAX_NAME_BYTES.to_string()),
        ("MAX_ARGS_BYTES", MAX_ARGS_BYTES.to_string()),
        ("MAX_EVENT_BYTES", MAX_EVENT_BYTES.to_string()),
        ("MAX_PENDING_FORMS", MAX_PENDING_FORMS.to_string()),
        ("MAX_TICK_INTERVALS", MAX_TICK_INTERVALS.to_string()),
        ("MAX_LOC_WATCHES", MAX_LOC_WATCHES.to_string()),
        (
            "MIN_LOC_WATCH_INTERVAL_MS",
            MIN_LOC_WATCH_INTERVAL_MS.to_string(),
        ),
    ];
    for (name, value) in limits {
        assert!(
            WANTS_PROTOCOL_MD.contains(name),
            "WANTS_PROTOCOL.md missing constant {name}"
        );
        assert!(
            WANTS_PROTOCOL_MD.contains(&value),
            "WANTS_PROTOCOL.md missing value {value} for {name}"
        );
    }

    assert_eq!(PRODUCTION_CATALOG_ENTRIES.len(), 110);
    let platform_modules = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .filter(|e| e.kind == ProviderKind::PlatformModule)
        .count();
    assert_eq!(platform_modules, 13);
    assert_eq!(PRODUCTION_CATALOG_ENTRIES.len() - platform_modules, 97);

    for entry in PRODUCTION_CATALOG_ENTRIES {
        let needle = format!("`{}`", entry.name);
        assert!(
            WANTS_PROTOCOL_MD.contains(&needle),
            "WANTS_PROTOCOL.md missing catalog entry {}",
            entry.name
        );
    }
}

#[test]
fn parse_wants_enforces_size_count_duplicate_key_args_and_loc_watch_limits()
-> Result<(), Box<dyn Error>> {
    // Oracle: parse_wants rejects inputs exceeding MAX_WANTS_BYTES,
    // MAX_WANTS_ENTRIES, MAX_LOC_WATCHES, duplicate JSON keys, and
    // non-object/non-null args.
    let pad_len = MAX_WANTS_BYTES.saturating_sub(2);
    let exact = format!("{{{}}}", " ".repeat(pad_len));
    assert_eq!(exact.len(), MAX_WANTS_BYTES);
    assert!(parse_wants(&exact).is_ok());
    let over = format!("{{{}}}", " ".repeat(pad_len + 1));
    assert!(parse_wants(&over).is_err());

    let subs_64: Vec<String> = (0..MAX_WANTS_ENTRIES)
        .map(|i| format!("\"s{i}\""))
        .collect();
    let doc_subs_64 = format!("{{\"subscribe\":[{}]}}", subs_64.join(","));
    assert!(parse_wants(&doc_subs_64).is_ok());

    let subs_65: Vec<String> = (0..=MAX_WANTS_ENTRIES)
        .map(|i| format!("\"s{i}\""))
        .collect();
    let doc_subs_65 = format!("{{\"subscribe\":[{}]}}", subs_65.join(","));
    assert!(parse_wants(&doc_subs_65).is_err());

    let reqs_64: Vec<String> = (0..MAX_WANTS_ENTRIES)
        .map(|i| format!("{{\"id\":\"r{i}\",\"cap\":\"time.now\"}}"))
        .collect();
    let doc_reqs_64 = format!("{{\"requests\":[{}]}}", reqs_64.join(","));
    assert!(parse_wants(&doc_reqs_64).is_ok());

    let reqs_65: Vec<String> = (0..=MAX_WANTS_ENTRIES)
        .map(|i| format!("{{\"id\":\"r{i}\",\"cap\":\"time.now\"}}"))
        .collect();
    let doc_reqs_65 = format!("{{\"requests\":[{}]}}", reqs_65.join(","));
    assert!(parse_wants(&doc_reqs_65).is_err());

    // Duplicate keys anywhere must fail.
    assert!(parse_wants(r#"{"v":1,"v":2}"#).is_err());
    assert!(
        parse_wants(r#"{"requests":[{"id":"r0","cap":"time.now","cap":"chat.say"}]}"#).is_err()
    );

    // args must be an object or null/absent.
    assert!(parse_wants(r#"{"requests":[{"id":"r0","cap":"time.now","args":null}]}"#).is_ok());
    assert!(parse_wants(r#"{"requests":[{"id":"r0","cap":"time.now","args":{}}]}"#).is_ok());
    for bad in ["1", "\"x\"", "[]", "true"] {
        let doc = format!(r#"{{"requests":[{{"id":"r0","cap":"records.read","args":{bad}}}]}}"#);
        assert!(parse_wants(&doc).is_err(), "args={bad} must be rejected");
    }

    // MAX_LOC_WATCHES = 4 enforced at parse time.
    let watches_4: Vec<String> = (0..MAX_LOC_WATCHES)
        .map(|i| {
            format!(
                "\"loc.watch:{}\"",
                MIN_LOC_WATCH_INTERVAL_MS + (i as u64) * 1_000
            )
        })
        .collect();
    let doc_w4 = format!("{{\"subscribe\":[{}]}}", watches_4.join(","));
    assert!(parse_wants(&doc_w4).is_ok());

    let watches_5: Vec<String> = (0..=MAX_LOC_WATCHES)
        .map(|i| {
            format!(
                "\"loc.watch:{}\"",
                MIN_LOC_WATCH_INTERVAL_MS + (i as u64) * 1_000
            )
        })
        .collect();
    let doc_w5 = format!("{{\"subscribe\":[{}]}}", watches_5.join(","));
    assert!(parse_wants(&doc_w5).is_err());
    Ok(())
}

#[test]
fn ungranted_cap_emits_cap_denied_and_granted_cap_emits_ok() -> Result<(), Box<dyn Error>> {
    // Oracle: CapLedger returns CapError::denied() ("cap_denied") for an
    // allowed-but-ungranted cap and Allow for a granted cap; result_event and
    // subscription_refused_event serialize the exact wire shapes.
    let mut ledger = CapLedger::new(BTreeSet::from(["time.now".to_owned()]), false);
    ledger.set_allowed(BTreeSet::from([
        "time.now".to_owned(),
        "chat.say".to_owned(),
    ]));

    match ledger.decide("chat.say") {
        Decision::Deny(err) => {
            assert_eq!(err.code(), "cap_denied");
            let req_ev: serde_json::Value =
                serde_json::from_str(&result_event("r1", Err(err.clone())))?;
            assert_eq!(req_ev["cap"], "result");
            assert_eq!(req_ev["id"], "r1");
            assert_eq!(req_ev["ok"], false);
            assert_eq!(req_ev["error"], "cap_denied");

            let sub_ev: serde_json::Value =
                serde_json::from_str(&subscription_refused_event("players", &err))?;
            assert_eq!(sub_ev["cap"], "subscription");
            assert_eq!(sub_ev["spec"], "players");
            assert_eq!(sub_ev["ok"], false);
            assert_eq!(sub_ev["error"], "cap_denied");
        }
        other => return Err(format!("expected Deny(cap_denied), got {other:?}").into()),
    }

    match ledger.decide("time.now") {
        Decision::Allow => {
            let ok_ev: serde_json::Value =
                serde_json::from_str(&result_event("r2", Ok(serde_json::json!({"ms": 42}))))?;
            assert_eq!(ok_ev["cap"], "result");
            assert_eq!(ok_ev["id"], "r2");
            assert_eq!(ok_ev["ok"], true);
            assert_eq!(ok_ev["value"]["ms"], 42);
        }
        other => return Err(format!("expected Allow, got {other:?}").into()),
    }

    // Advisory reason field is preserved when present.
    let with_reason: serde_json::Value = serde_json::from_str(&result_event(
        "r3",
        Err(CapError::denied_with("not granted")),
    ))?;
    assert_eq!(with_reason["error"], "cap_denied");
    assert_eq!(with_reason["reason"], "not granted");
    Ok(())
}

proptest! {
    #[test]
    fn parse_wants_rejects_oversized_documents(extra in 1usize..256) {
        // Oracle: every document strictly larger than MAX_WANTS_BYTES is rejected.
        let pad = MAX_WANTS_BYTES.saturating_sub(2) + extra;
        let doc = format!("{{{}}}", " ".repeat(pad));
        prop_assert!(doc.len() > MAX_WANTS_BYTES);
        prop_assert!(parse_wants(&doc).is_err());
    }
}
