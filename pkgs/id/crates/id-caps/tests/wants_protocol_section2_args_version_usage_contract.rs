//! Contract tests pinning `WANTS_PROTOCOL.md` Section 2 (`## 2. Enforced Limits`)
//! `parse_wants` boundaries for `MAX_ARGS_BYTES` (compact serialized JSON),
//! `WANTS_VERSION` and duplicate-key rejection, UTF-8 byte-length `MAX_NAME_BYTES`
//! and control-character guards, plus `UNKNOWN_CAP_USAGE_KEY`, `CapLedger::set_allowed`,
//! `validate_grant_names`, and `validate_ceiling_names`.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CLIENT_FILE_READ_NAME, CapError, CapLedger, CapUsage, Decision, MAX_ARGS_BYTES,
    MAX_NAME_BYTES, UNKNOWN_CAP_USAGE_KEY, WANTS_VERSION, parse_wants, validate_ceiling_names,
    validate_grant_names,
};

#[test]
fn parse_wants_enforces_exact_max_args_bytes_on_compact_json_and_rejects_non_object_args()
-> Result<(), String> {
    assert_eq!(MAX_ARGS_BYTES, 8_192);

    // Compact JSON for {"p":"<n ascii chars>"} is 8 + n bytes:
    // {"p":""} has length 8, so n = MAX_ARGS_BYTES - 8 yields exactly 8192 bytes.
    let exact_value = "a".repeat(MAX_ARGS_BYTES - 8);
    // Include extra pretty-print whitespace in the outer JSON to verify parse_wants
    // measures compact serialized args bytes (serde_json::to_vec(&args)).
    let exact_doc = format!(
        "{{\n  \"v\": 1,\n  \"requests\": [\n    {{\n      \"id\": \"r1\",\n      \"cap\": \"kv.set\",\n      \"args\": {{ \"p\" : \"{exact_value}\" }}\n    }}\n  ]\n}}"
    );
    let parsed = parse_wants(&exact_doc).map_err(|err| err.to_string())?;
    assert_eq!(parsed.requests.len(), 1);
    let compact = serde_json::to_vec(&parsed.requests[0].args).map_err(|err| err.to_string())?;
    assert_eq!(compact.len(), MAX_ARGS_BYTES);

    let over_value = "a".repeat(MAX_ARGS_BYTES - 7);
    let over_doc = format!(
        r#"{{"v":1,"requests":[{{"id":"r1","cap":"kv.set","args":{{"p":"{over_value}"}}}}]}}"#
    );
    let over_err = match parse_wants(&over_doc) {
        Ok(_) => return Err("expected MAX_ARGS_BYTES + 1 to be rejected".to_owned()),
        Err(err) => err.to_string(),
    };
    assert!(
        over_err.contains("request args exceed 8192 bytes"),
        "unexpected error: {over_err}"
    );

    // Absent args and explicit null normalize to Value::Null.
    let null_doc = r#"{"requests":[{"id":"a","cap":"time.now"},{"id":"b","cap":"time.now","args":null}]}"#;
    let parsed_null = parse_wants(null_doc).map_err(|err| err.to_string())?;
    assert_eq!(parsed_null.requests.len(), 2);
    assert!(parsed_null.requests[0].args.is_null());
    assert!(parsed_null.requests[1].args.is_null());

    // Non-object, non-null args fail with their exact diagnostic type label.
    for (bad_args, expected_label) in [
        ("42", "a number"),
        (r#""text""#, "a string"),
        ("[1,2]", "an array"),
        ("true", "a boolean"),
    ] {
        let doc = format!(
            r#"{{"requests":[{{"id":"r1","cap":"records.read","args":{bad_args}}}]}}"#
        );
        let err = match parse_wants(&doc) {
            Ok(_) => return Err(format!("expected {expected_label} args to fail")),
            Err(err) => err.to_string(),
        };
        assert!(
            err.contains(&format!("request args must be a JSON object or null, not {expected_label}")),
            "unexpected error for {bad_args}: {err}"
        );
    }

    Ok(())
}

#[test]
fn parse_wants_enforces_wants_version_and_rejects_duplicate_keys() -> Result<(), String> {
    assert_eq!(WANTS_VERSION, 1);

    let omitted = parse_wants("{}").map_err(|err| err.to_string())?;
    assert!(omitted.subscribe.is_empty());
    assert!(omitted.requests.is_empty());

    let explicit_v1 = parse_wants(r#"{"v":1}"#).map_err(|err| err.to_string())?;
    assert!(explicit_v1.subscribe.is_empty());

    for bad_v in ["0", "2", r#""1""#, "true", "null", "1.0", "-1"] {
        let doc = format!(r#"{{"v":{bad_v}}}"#);
        let err = match parse_wants(&doc) {
            Ok(_) => return Err(format!("expected version {bad_v} to be rejected")),
            Err(err) => err.to_string(),
        };
        assert!(
            err.contains("unsupported wants version"),
            "unexpected error for v={bad_v}: {err}"
        );
    }

    // Duplicate keys must be rejected rather than silently taking last-wins.
    for dup_doc in [
        r#"{"v":2,"v":1}"#,
        r#"{"requests":[],"requests":[]}"#,
    ] {
        let err = match parse_wants(dup_doc) {
            Ok(_) => return Err(format!("expected duplicate-key doc {dup_doc} to fail")),
            Err(err) => err.to_string(),
        };
        assert!(
            err.contains("wants is not JSON"),
            "unexpected duplicate-key error for {dup_doc}: {err}"
        );
    }

    Ok(())
}

#[test]
fn parse_wants_enforces_utf8_byte_length_max_name_bytes_and_id_control_char_guard()
-> Result<(), String> {
    assert_eq!(MAX_NAME_BYTES, 64);

    // 16 four-byte UTF-8 characters = 64 bytes (exact MAX_NAME_BYTES).
    let exact_utf8_id = "\u{1F600}".repeat(MAX_NAME_BYTES / 4);
    assert_eq!(exact_utf8_id.len(), MAX_NAME_BYTES);
    let ok_doc = format!(
        r#"{{"requests":[{{"id":"{exact_utf8_id}","cap":"time.now"}}]}}"#
    );
    let parsed = parse_wants(&ok_doc).map_err(|err| err.to_string())?;
    assert_eq!(parsed.requests[0].id, exact_utf8_id);

    // 65 bytes (16 emoji + 1 ASCII byte) exceeds MAX_NAME_BYTES.
    let over_utf8_id = format!("{exact_utf8_id}a");
    assert_eq!(over_utf8_id.len(), MAX_NAME_BYTES + 1);
    let over_doc = format!(
        r#"{{"requests":[{{"id":"{over_utf8_id}","cap":"time.now"}}]}}"#
    );
    let over_err = match parse_wants(&over_doc) {
        Ok(_) => return Err("expected 65-byte UTF-8 id to fail".to_owned()),
        Err(err) => err.to_string(),
    };
    assert!(
        over_err.contains("request id must be 1 to 64 bytes without control characters"),
        "unexpected error: {over_err}"
    );

    // Control characters inside request id are rejected even when well under 64 bytes.
    for escaped_id in [r"a\tb", r"a\nb", r"a\u0000b", r"a\u007fb"] {
        let doc = format!(
            r#"{{"requests":[{{"id":"{escaped_id}","cap":"time.now"}}]}}"#
        );
        let err = match parse_wants(&doc) {
            Ok(_) => return Err(format!("expected control-char id {escaped_id} to fail")),
            Err(err) => err.to_string(),
        };
        assert!(
            err.contains("without control characters"),
            "unexpected error for {escaped_id}: {err}"
        );
    }

    Ok(())
}

#[test]
fn unknown_cap_usage_key_and_grant_ceiling_validators_bound_capability_names() -> Result<(), String>
{
    assert_eq!(UNKNOWN_CAP_USAGE_KEY, "<unknown>");

    // Even with grant_on_use=true and varied actor_permits, distinct unknown names
    // must aggregate into the single UNKNOWN_CAP_USAGE_KEY bucket and never grant.
    let mut ledger = CapLedger::new(BTreeSet::new(), true);
    let unknowns = ["guest.unknown.1", "guest.unknown.2", "guest.unknown.3"];
    for (idx, name) in unknowns.iter().enumerate() {
        let decision = ledger.decide_for(name, idx % 2 == 0);
        assert_eq!(decision, Decision::Deny(CapError::unknown()));
    }
    assert_eq!(ledger.usage().len(), 1);
    assert_eq!(
        ledger.usage().get(UNKNOWN_CAP_USAGE_KEY),
        Some(&CapUsage {
            allowed: 0,
            denied: unknowns.len() as u64,
        })
    );
    assert!(ledger.granted().is_empty());

    // CapLedger::set_allowed silently drops unknown capability names.
    let mut mixed_allowed = BTreeSet::new();
    mixed_allowed.insert("time.now".to_owned());
    mixed_allowed.insert(CLIENT_FILE_READ_NAME.to_owned());
    mixed_allowed.insert("not.a.real.cap".to_owned());
    ledger.set_allowed(mixed_allowed);
    assert!(ledger.allowed().contains("time.now"));
    assert!(ledger.allowed().contains(CLIENT_FILE_READ_NAME));
    assert!(!ledger.allowed().contains("not.a.real.cap"));

    // validate_grant_names accepts "*" and known caps (including client.*), rejects unknown.
    validate_grant_names(&[
        "*".to_owned(),
        "time.now".to_owned(),
        CLIENT_FILE_READ_NAME.to_owned(),
    ])
    .map_err(|err| err.to_string())?;
    assert!(validate_grant_names(&["definitely.unknown".to_owned()]).is_err());

    // validate_ceiling_names rejects "*" and unknown names, accepts known caps.
    validate_ceiling_names(&["time.now".to_owned(), CLIENT_FILE_READ_NAME.to_owned()])
        .map_err(|err| err.to_string())?;
    let wildcard_err = match validate_ceiling_names(&["*".to_owned()]) {
        Ok(()) => return Err("expected validate_ceiling_names to reject `*`".to_owned()),
        Err(err) => err.to_string(),
    };
    assert!(
        wildcard_err.contains("a capability ceiling lists names; `*` only grants"),
        "unexpected error: {wildcard_err}"
    );
    assert!(validate_ceiling_names(&["definitely.unknown".to_owned()]).is_err());

    Ok(())
}
