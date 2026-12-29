//! Contract tests pinning `WANTS_PROTOCOL.md` §1 `Subscription` canonical
//! ordering and round-trip idempotence, `request.args` compact re-serialization
//! budget (`MAX_ARGS_BYTES`) vs raw whitespace (`MAX_WANTS_BYTES`), per-object
//! duplicate-key scoping, and control-character asymmetry across `id` / `cap` /
//! `subscribe`.

use id_caps::world_caps::{
    MAX_ARGS_BYTES, MAX_WANTS_BYTES, MIN_LOC_WATCH_INTERVAL_MS, Subscription, parse_wants,
};
use serde_json::json;

#[test]
fn section1_subscription_ordering_and_canonical_spec_roundtrip_idempotence() -> Result<(), String> {
    let ordered = [
        Subscription::Players,
        Subscription::Tick(1),
        Subscription::Tick(u64::MAX),
        Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS),
        Subscription::LocWatch(u64::MAX),
        Subscription::Unknown(String::from("alpha.sub")),
        Subscription::Unknown(String::from("zeta.sub")),
    ];

    for pair in ordered.windows(2) {
        if let [left, right] = pair {
            assert!(
                left < right,
                "expected {left:?} < {right:?} in BTreeSet canonical order"
            );
        }
    }

    for sub in &ordered {
        let canonical_spec = sub.spec();
        assert_eq!(
            Subscription::parse(&canonical_spec),
            *sub,
            "Subscription::parse(sub.spec()) must be idempotent for {sub:?}"
        );
    }

    let doc = json!({
        "v": 1,
        "subscribe": [
            "time.tick:00001",
            "time.tick:+1",
            "time.tick:+00001",
            "loc.watch",
            "loc.watch:5000",
            "loc.watch:005000",
            "loc.watch:+5000"
        ]
    });
    let raw = serde_json::to_string(&doc).map_err(|err| format!("serialize failed: {err}"))?;
    let parsed = parse_wants(&raw).map_err(|err| format!("parse_wants failed: {err}"))?;

    let specs: Vec<String> = parsed.subscribe.iter().map(Subscription::spec).collect();
    assert_eq!(
        specs,
        vec![String::from("time.tick:1"), String::from("loc.watch:5000")]
    );

    Ok(())
}

#[test]
fn section1_args_compact_byte_budget_ignores_raw_whitespace_and_counts_json_escapes()
-> Result<(), String> {
    // 20,000 spaces of raw whitespace in args is well above MAX_ARGS_BYTES (8192),
    // yet compact re-serialization is tiny and the whole document fits in MAX_WANTS_BYTES.
    let spaces = " ".repeat(20_000);
    let padded_doc = format!(
        r#"{{"v":1,"requests":[{{"id":"ws","cap":"chat.say","args":{{{spaces}"text":{spaces}"hi"{spaces}}}}}]}}"#
    );
    assert!(padded_doc.len() > MAX_ARGS_BYTES);
    assert!(padded_doc.len() <= MAX_WANTS_BYTES);
    let parsed = parse_wants(&padded_doc)
        .map_err(|err| format!("whitespace-padded args should succeed: {err}"))?;
    assert_eq!(parsed.requests.len(), 1);

    // Exact MAX_ARGS_BYTES compact object: {"a":"<payload>"} -> 8 bytes overhead.
    let overhead = 8usize;
    let exact_payload = "x".repeat(MAX_ARGS_BYTES - overhead);
    let exact_args = json!({ "a": exact_payload });
    let exact_compact =
        serde_json::to_vec(&exact_args).map_err(|err| format!("to_vec failed: {err}"))?;
    assert_eq!(exact_compact.len(), MAX_ARGS_BYTES);

    let exact_doc = json!({
        "v": 1,
        "requests": [{ "id": "exact", "cap": "kv.set", "args": exact_args }]
    });
    let exact_raw =
        serde_json::to_string(&exact_doc).map_err(|err| format!("serialize failed: {err}"))?;
    assert!(parse_wants(&exact_raw).is_ok());

    // One byte over MAX_ARGS_BYTES via JSON escaping (`"` serializes as `\"`, 2 bytes).
    let escaped_payload = format!("{}\"", "x".repeat(MAX_ARGS_BYTES - overhead - 1));
    let over_args = json!({ "a": escaped_payload });
    let over_compact =
        serde_json::to_vec(&over_args).map_err(|err| format!("to_vec failed: {err}"))?;
    assert_eq!(over_compact.len(), MAX_ARGS_BYTES + 1);

    let over_doc = json!({
        "v": 1,
        "requests": [{ "id": "over", "cap": "kv.set", "args": over_args }]
    });
    let over_raw =
        serde_json::to_string(&over_doc).map_err(|err| format!("serialize failed: {err}"))?;
    let outcome = parse_wants(&over_raw);
    assert!(outcome.is_err());
    if let Err(err) = outcome {
        let msg = format!("{err}");
        assert!(
            msg.contains("request args exceed 8192 bytes"),
            "unexpected error: {msg}"
        );
    }

    Ok(())
}

#[test]
fn section1_duplicate_keys_are_scoped_per_object_and_rejected_at_every_depth() -> Result<(), String>
{
    // Identical keys in distinct sibling objects are valid.
    let sibling_doc = r#"{
        "v": 1,
        "requests": [
            { "id": "r1", "cap": "chat.say", "args": { "text": "one" } },
            { "id": "r2", "cap": "chat.say", "args": { "text": "two" } }
        ]
    }"#;
    let parsed = parse_wants(sibling_doc)
        .map_err(|err| format!("sibling objects with same key should succeed: {err}"))?;
    assert_eq!(parsed.requests.len(), 2);

    let duplicate_cases = [
        r#"{"v":1,"v":1}"#,
        r#"{"ignored":1,"ignored":2}"#,
        r#"{"requests":[{"id":"r1","id":"r2","cap":"time.now"}]}"#,
        r#"{"requests":[{"id":"r1","cap":"chat.say","args":{"text":"a","text":"b"}}]}"#,
        r#"{"requests":[{"id":"r1","cap":"chat.say","args":{"items":[{"k":1,"k":2}]}}]}"#,
    ];

    for bad in duplicate_cases {
        assert!(
            parse_wants(bad).is_err(),
            "duplicate key document must be rejected: {bad}"
        );
    }

    Ok(())
}

#[test]
fn section1_control_char_asymmetry_rejects_request_id_but_preserves_cap_and_subscribe()
-> Result<(), String> {
    let rejected_ids = [
        "bad\u{0000}id",
        "bad\tid",
        "bad\nid",
        "bad\rid",
        "bad\u{007f}id",
        "bad\u{0080}id",
        "bad\u{009f}id",
    ];

    for bad_id in rejected_ids {
        let doc = json!({
            "v": 1,
            "requests": [{ "id": bad_id, "cap": "time.now" }]
        });
        let raw = serde_json::to_string(&doc).map_err(|err| format!("serialize failed: {err}"))?;
        assert!(
            parse_wants(&raw).is_err(),
            "control char in request.id must be rejected: {bad_id:?}"
        );
    }

    // Printable ASCII, NBSP (\u{00a0}), and accented Unicode are allowed in request.id,
    // while control characters are allowed at parse time in subscribe and request.cap.
    let valid_id = "ok ~ \u{00a0} é";
    let ctrl_sub = "custom\tsub";
    let ctrl_cap = "custom\u{007f}cap";

    let doc = json!({
        "v": 1,
        "subscribe": [ctrl_sub],
        "requests": [{ "id": valid_id, "cap": ctrl_cap }]
    });
    let raw = serde_json::to_string(&doc).map_err(|err| format!("serialize failed: {err}"))?;
    let parsed = parse_wants(&raw).map_err(|err| format!("asymmetry doc failed: {err}"))?;

    assert!(
        parsed
            .subscribe
            .contains(&Subscription::Unknown(ctrl_sub.to_owned()))
    );
    assert_eq!(parsed.requests.len(), 1);
    if let Some(req) = parsed.requests.first() {
        assert_eq!(req.id, valid_id);
        assert_eq!(req.cap, ctrl_cap);
    }

    Ok(())
}
