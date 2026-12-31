//! Contract tests for `WANTS_PROTOCOL.md` §2 (`Enforced Limits` — `MAX_WANTS_BYTES` and
//! `MAX_WANTS_ENTRIES` exact boundaries in `parse_wants`):
//! - `MAX_WANTS_BYTES` (`65_536`): a 65,536-byte JSON document succeeds; 65,537 bytes fails
//! - `MAX_WANTS_ENTRIES` (`64`): 64 `subscribe` entries and 64 `requests` entries succeed;
//!   65 entries in either array fails
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{MAX_WANTS_BYTES, MAX_WANTS_ENTRIES, parse_wants};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn parse_wants_enforces_exact_max_wants_bytes_ceiling() -> TestResult {
    assert_eq!(MAX_WANTS_BYTES, 64 * 1024);

    let prefix = r#"{"v":1}"#;
    let exact = format!("{prefix}{}", " ".repeat(MAX_WANTS_BYTES - prefix.len()));
    assert_eq!(exact.len(), MAX_WANTS_BYTES);
    assert!(parse_wants(&exact)?.requests.is_empty());

    let over = format!("{exact} ");
    assert_eq!(over.len(), MAX_WANTS_BYTES + 1);
    assert!(parse_wants(&over).is_err());
    Ok(())
}

#[test]
fn parse_wants_enforces_exact_max_wants_entries_for_subscribe_and_requests() -> TestResult {
    assert_eq!(MAX_WANTS_ENTRIES, 64);

    let subs_ok: Vec<String> = (0..MAX_WANTS_ENTRIES).map(|i| format!("ev.{i}")).collect();
    let reqs_ok: Vec<serde_json::Value> = (0..MAX_WANTS_ENTRIES)
        .map(|i| serde_json::json!({"id": format!("r{i}"), "cap": "time.now"}))
        .collect();
    let ok_doc = serde_json::json!({"v": 1, "subscribe": subs_ok, "requests": reqs_ok});
    let parsed = parse_wants(&ok_doc.to_string())?;
    assert_eq!(parsed.subscribe.len(), MAX_WANTS_ENTRIES);
    assert_eq!(parsed.requests.len(), MAX_WANTS_ENTRIES);

    let subs_over: Vec<String> = (0..=MAX_WANTS_ENTRIES).map(|i| format!("ev.{i}")).collect();
    assert!(parse_wants(&serde_json::json!({"subscribe": subs_over}).to_string()).is_err());

    let reqs_over: Vec<serde_json::Value> = (0..=MAX_WANTS_ENTRIES)
        .map(|i| serde_json::json!({"id": format!("r{i}"), "cap": "time.now"}))
        .collect();
    assert!(parse_wants(&serde_json::json!({"requests": reqs_over}).to_string()).is_err());
    Ok(())
}
