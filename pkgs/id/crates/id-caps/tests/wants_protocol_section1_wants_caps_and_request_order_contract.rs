//! Contract tests for `WANTS_PROTOCOL.md` §1 (`Document Schema (parse_wants)` — `Wants::caps()`
//! capability union and `requests[]` declaration-order preservation):
//! - `Wants::caps()` returns the deduplicated `BTreeSet<String>` of all capability names needed
//!   by both `subscribe` (mapping parameterized `time.tick:<ms>` -> `"time.tick"` and
//!   `loc.watch:<ms>` -> `"loc.watch"`, preserving unknown specs verbatim) and `requests`
//! - `Wants.requests` preserves the exact input order from the JSON document
//!
//! Refs #2341, #31813.

use std::collections::BTreeSet;

use id_caps::world_caps::parse_wants;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn wants_caps_unions_subscriptions_and_requests_and_preserves_request_order() -> TestResult {
    let doc = r#"{
        "v": 1,
        "subscribe": ["time.tick:500", "loc.watch:10000", "players", "custom.ev"],
        "requests": [
            {"id": "z_first", "cap": "kv.get", "args": {"key": "a"}},
            {"id": "a_second", "cap": "time.now"},
            {"id": "m_third", "cap": "kv.get", "args": {"key": "b"}}
        ]
    }"#;
    let wants = parse_wants(doc)?;

    let ids: Vec<&str> = wants.requests.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, vec!["z_first", "a_second", "m_third"]);

    let expected_caps: BTreeSet<String> = [
        "custom.ev",
        "kv.get",
        "loc.watch",
        "players",
        "time.now",
        "time.tick",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert_eq!(wants.caps(), expected_caps);
    Ok(())
}
