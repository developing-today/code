//! ABI.md drift-audit note (2027-01-02): pure Rust host-side contract test.
//! Verifies `id_caps::world_caps::{MAX_WANTS_ENTRIES, MAX_NAME_BYTES, parse_wants}`
//! only; defines no `wasm32` `web_*` exports, `plaza_*` guest ABI v1 symbols,
//! or `roc_init`/`roc_update`/`roc_view` native stdio callbacks.
//! Contract tests for `WANTS_PROTOCOL.md` §2 (`Enforced Limits` — `MAX_WANTS_ENTRIES` and
//! `MAX_NAME_BYTES` exact boundary enforcement):
//! - `MAX_WANTS_ENTRIES` (`64`) applies independently to `subscribe` and `requests`: 64 entries
//!   each in the same document is accepted, while 65 in either array is rejected
//! - `MAX_NAME_BYTES` (`64`) applies to `subscribe` specs, `request.id`, and `request.cap`:
//!   64-byte values are accepted and 65-byte values are rejected
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{MAX_NAME_BYTES, MAX_WANTS_ENTRIES, parse_wants};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn max_wants_entries_accepts_64_each_and_rejects_65_in_either_array() -> TestResult {
    assert_eq!(MAX_WANTS_ENTRIES, 64);

    let subs_64: Vec<serde_json::Value> = (0..MAX_WANTS_ENTRIES)
        .map(|i| serde_json::Value::String(format!("sub.{i}")))
        .collect();
    let reqs_64: Vec<serde_json::Value> = (0..MAX_WANTS_ENTRIES)
        .map(|i| serde_json::json!({"id": format!("r{i}"), "cap": "time.now"}))
        .collect();

    let both_max = serde_json::json!({"v": 1, "subscribe": subs_64, "requests": reqs_64});
    let parsed = parse_wants(&both_max.to_string())?;
    assert_eq!(parsed.subscribe.len(), MAX_WANTS_ENTRIES);
    assert_eq!(parsed.requests.len(), MAX_WANTS_ENTRIES);

    let subs_65: Vec<serde_json::Value> = (0..=MAX_WANTS_ENTRIES)
        .map(|i| serde_json::Value::String(format!("sub.{i}")))
        .collect();
    assert!(parse_wants(&serde_json::json!({"subscribe": subs_65}).to_string()).is_err());

    let reqs_65: Vec<serde_json::Value> = (0..=MAX_WANTS_ENTRIES)
        .map(|i| serde_json::json!({"id": format!("r{i}"), "cap": "time.now"}))
        .collect();
    assert!(parse_wants(&serde_json::json!({"requests": reqs_65}).to_string()).is_err());
    Ok(())
}

#[test]
fn max_name_bytes_accepts_64_and_rejects_65_for_subscribe_id_and_cap() -> TestResult {
    assert_eq!(MAX_NAME_BYTES, 64);
    let ok = "a".repeat(MAX_NAME_BYTES);
    let over = "a".repeat(MAX_NAME_BYTES + 1);

    let valid = serde_json::json!({
        "v": 1,
        "subscribe": [ok],
        "requests": [{"id": ok, "cap": ok}],
    });
    let parsed = parse_wants(&valid.to_string())?;
    assert_eq!(parsed.subscribe.len(), 1);
    assert_eq!(parsed.requests.len(), 1);

    let bad_sub = serde_json::json!({"subscribe": [over]});
    let bad_id = serde_json::json!({"requests": [{"id": over, "cap": "time.now"}]});
    let bad_cap = serde_json::json!({"requests": [{"id": "r0", "cap": over}]});
    for bad in [bad_sub, bad_id, bad_cap] {
        assert!(parse_wants(&bad.to_string()).is_err());
    }
    Ok(())
}
