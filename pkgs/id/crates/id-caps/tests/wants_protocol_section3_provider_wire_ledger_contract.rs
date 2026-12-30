//! Contract tests pinning `WANTS_PROTOCOL.md` §3 wire framing, provider-level
//! advisory refusal parity (`http_request` / `ws_connect`), and default-ceiling
//! `CapLedger` precedence (`Refs #2341`, `Refs #7621`, `Refs #7929`, `Refs #10930`,
//! `Refs #20792`).

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, bail, ensure};
use id_caps::http_request::{http_request_result_value, validate_http_request};
use id_caps::world_caps::{
    CapError, CapLedger, Decision, MAX_EVENT_BYTES, UNKNOWN_CAP_USAGE_KEY, default_ceiling_names,
    result_event,
};
use id_caps::ws_connect::{
    check_negotiated_protocol, validate_net_close, validate_net_connect, validate_net_send,
    validate_ws_close, validate_ws_connect, validate_ws_send,
};
use serde_json::{Value, json};

fn parse_wire_object(raw: &str) -> Result<serde_json::Map<String, Value>> {
    let parsed: Value = serde_json::from_str(raw)?;
    match parsed {
        Value::Object(map) => Ok(map),
        other => bail!("expected JSON object wire event, got {other:?}"),
    }
}

fn assert_five_key_refusal_wire(
    request_id: &str,
    error: CapError,
    expected_code: &str,
    expected_reason: &str,
) -> Result<()> {
    let wire = result_event(request_id, Err(error));
    ensure!(
        wire.len() <= MAX_EVENT_BYTES,
        "provider refusal wire event exceeded MAX_EVENT_BYTES: {}",
        wire.len()
    );
    let obj = parse_wire_object(&wire)?;
    ensure!(
        obj.len() == 5,
        "expected 5-key refusal wire event for {expected_reason}, got keys {:?}",
        obj.keys().collect::<Vec<_>>()
    );
    ensure!(obj.get("cap") == Some(&json!("result")));
    ensure!(obj.get("id") == Some(&json!(request_id)));
    ensure!(obj.get("ok") == Some(&json!(false)));
    ensure!(
        obj.get("error") == Some(&json!(expected_code)),
        "expected error {expected_code:?} for {expected_reason:?}, got {:?}",
        obj.get("error")
    );
    ensure!(
        obj.get("reason") == Some(&json!(expected_reason)),
        "expected reason {expected_reason:?}, got {:?}",
        obj.get("reason")
    );
    Ok(())
}

#[test]
fn result_event_counts_utf8_and_escaped_bytes_and_strips_reason_on_overflow() -> Result<()> {
    // JSON-escaped request ID (`\"` and `\\` double byte length on the wire).
    let escaped_id = "req\"\\escape";
    let base_ok = result_event(escaped_id, Ok(json!("")));
    let exact_ok_fill = MAX_EVENT_BYTES
        .checked_sub(base_ok.len())
        .ok_or_else(|| anyhow::anyhow!("base ok envelope exceeds MAX_EVENT_BYTES"))?;

    // Exact MAX_EVENT_BYTES boundary passes with escaped ID intact.
    let at_limit = result_event(escaped_id, Ok(json!("a".repeat(exact_ok_fill))));
    ensure!(at_limit.len() == MAX_EVENT_BYTES);
    let at_limit_obj = parse_wire_object(&at_limit)?;
    ensure!(at_limit_obj.get("ok") == Some(&json!(true)));
    ensure!(at_limit_obj.get("id") == Some(&json!(escaped_id)));

    // One extra UTF-8 byte trips `result_too_large` (4-key fallback, no `reason`).
    let over_by_one = result_event(escaped_id, Ok(json!("a".repeat(exact_ok_fill + 1))));
    let over_obj = parse_wire_object(&over_by_one)?;
    ensure!(over_obj.len() == 4);
    ensure!(over_obj.get("cap") == Some(&json!("result")));
    ensure!(over_obj.get("id") == Some(&json!(escaped_id)));
    ensure!(over_obj.get("ok") == Some(&json!(false)));
    ensure!(over_obj.get("error") == Some(&json!("result_too_large")));
    ensure!(!over_obj.contains_key("reason"));

    // Multi-byte UTF-8 value whose char count is well below MAX_EVENT_BYTES
    // still overflows when its UTF-8 byte length exceeds MAX_EVENT_BYTES.
    let multibyte_payload = "é".repeat(MAX_EVENT_BYTES / 2);
    let multibyte_wire = result_event("utf8-id", Ok(json!(multibyte_payload)));
    let multibyte_obj = parse_wire_object(&multibyte_wire)?;
    ensure!(multibyte_obj.get("error") == Some(&json!("result_too_large")));

    // An oversized advisory `reason` on `Err(CapError::failed_with(...))` is
    // replaced by the 4-key `result_too_large` fallback with `reason` stripped.
    let base_err = result_event("err-id", Err(CapError::failed_with("")));
    let exact_err_fill = MAX_EVENT_BYTES
        .checked_sub(base_err.len())
        .ok_or_else(|| anyhow::anyhow!("base err envelope exceeds MAX_EVENT_BYTES"))?;
    let err_at_limit = result_event(
        "err-id",
        Err(CapError::failed_with("r".repeat(exact_err_fill))),
    );
    ensure!(err_at_limit.len() == MAX_EVENT_BYTES);
    let err_at_limit_obj = parse_wire_object(&err_at_limit)?;
    ensure!(err_at_limit_obj.len() == 5);
    ensure!(err_at_limit_obj.get("error") == Some(&json!("failed")));
    ensure!(err_at_limit_obj.contains_key("reason"));

    let err_over = result_event(
        "err-id",
        Err(CapError::failed_with("r".repeat(exact_err_fill + 1))),
    );
    let err_over_obj = parse_wire_object(&err_over)?;
    ensure!(err_over_obj.len() == 4);
    ensure!(err_over_obj.get("error") == Some(&json!("result_too_large")));
    ensure!(!err_over_obj.contains_key("reason"));

    // Distinct from `result_too_large`: `http_request_result_value` fails with
    // `failed` + advisory `"response_too_large"` when even the headerless body
    // cannot fit inside `MAX_EVENT_BYTES`, rendering as a 5-key wire event.
    let huge_body = "A".repeat(MAX_EVENT_BYTES);
    let http_err = match http_request_result_value(
        "http-big",
        "https://example.com/big",
        200,
        BTreeMap::new(),
        &huge_body,
        huge_body.len(),
    ) {
        Ok(val) => bail!("expected response_too_large, got {val:?}"),
        Err(err) => err,
    };
    assert_five_key_refusal_wire("http-big", http_err, "failed", "response_too_large")?;

    Ok(())
}

#[test]
fn http_request_and_ws_net_refusals_reuse_stable_section3_codes_with_advisory_reasons() -> Result<()>
{
    // All `http_request` validation refusals map to `bad_args` + snake_case reason.
    let http_cases: [(&str, Value, &str); 7] = [
        ("h-args", json!({}), "malformed_args"),
        (
            "h-url",
            json!({"url": "ftp://example.com"}),
            "malformed_url",
        ),
        (
            "h-method",
            json!({"url": "https://example.com", "method": "TRACE"}),
            "method_not_allowed",
        ),
        (
            "h-hdr-bad",
            json!({"url": "https://example.com", "headers": {"X-Evil": "1"}}),
            "header_not_allowed",
        ),
        (
            "h-hdr-val",
            json!({"url": "https://example.com", "headers": {"accept": "bad\r\nval"}}),
            "header_value_invalid",
        ),
        (
            "h-hdr-dup",
            json!({"url": "https://example.com", "headers": {"Accept": "a", "accept": "b"}}),
            "duplicate_header",
        ),
        (
            "h-body",
            json!({"url": "https://example.com", "method": "GET", "body": "payload"}),
            "body_not_allowed",
        ),
    ];
    for (req_id, args, expected_reason) in http_cases {
        let err = match validate_http_request(&args) {
            Ok(req) => bail!("expected {expected_reason} for {req_id}, got {req:?}"),
            Err(err) => err,
        };
        assert_five_key_refusal_wire(req_id, err, "bad_args", expected_reason)?;
    }

    // `ws_connect`, `ws_send`, `ws_close`, `net_connect`, `net_send`, `net_close`
    // refusals reuse `bad_args` / `failed` and emit 5-key wire events.
    let ws_cases: [(&str, Value, &str); 6] = [
        ("w-args", json!({}), "malformed_args"),
        (
            "w-url",
            json!({"url": "http://example.com"}),
            "malformed_url",
        ),
        (
            "w-proto-bad",
            json!({"url": "wss://example.com", "protocols": ["bad proto"]}),
            "protocol_invalid",
        ),
        (
            "w-proto-dup",
            json!({"url": "wss://example.com", "protocols": ["chat", "chat"]}),
            "duplicate_protocol",
        ),
        (
            "w-msg-cap",
            json!({"url": "wss://example.com", "max_message_bytes": 0}),
            "message_cap_out_of_range",
        ),
        (
            "w-idle",
            json!({"url": "wss://example.com", "idle_timeout_ms": 1}),
            "idle_timeout_out_of_range",
        ),
    ];
    for (req_id, args, expected_reason) in ws_cases {
        let err = match validate_ws_connect(&args) {
            Ok(conn) => bail!("expected {expected_reason} for {req_id}, got {conn:?}"),
            Err(err) => err,
        };
        assert_five_key_refusal_wire(req_id, err, "bad_args", expected_reason)?;
    }

    let proto_err = match check_negotiated_protocol(&[String::from("chat")], Some("other")) {
        Ok(val) => bail!("expected protocol_not_offered, got {val:?}"),
        Err(err) => err,
    };
    assert_five_key_refusal_wire("w-neg", proto_err, "failed", "protocol_not_offered")?;

    let ws_send_err = match validate_ws_send(&json!({"socket": 1, "text": "a", "data": "QQ=="})) {
        Ok(val) => bail!("expected one_of_text_or_data, got {val:?}"),
        Err(err) => err,
    };
    assert_five_key_refusal_wire("w-send", ws_send_err, "bad_args", "one_of_text_or_data")?;

    let ws_close_err = match validate_ws_close(&json!({})) {
        Ok(val) => bail!("expected malformed_args, got {val:?}"),
        Err(err) => err,
    };
    assert_five_key_refusal_wire("w-close", ws_close_err, "bad_args", "malformed_args")?;

    let net_cases: [(&str, Value, &str); 3] = [
        (
            "n-port",
            json!({"host": "example.com", "port": 0}),
            "port_invalid",
        ),
        (
            "n-proto",
            json!({"host": "example.com", "port": 443, "protocol": "udp"}),
            "protocol_not_allowed",
        ),
        ("n-host", json!({"host": "", "port": 443}), "host_invalid"),
    ];
    for (req_id, args, expected_reason) in net_cases {
        let err = match validate_net_connect(&args) {
            Ok(conn) => bail!("expected {expected_reason} for {req_id}, got {conn:?}"),
            Err(err) => err,
        };
        assert_five_key_refusal_wire(req_id, err, "bad_args", expected_reason)?;
    }

    let net_send_err = match validate_net_send(&json!({})) {
        Ok(val) => bail!("expected malformed_args, got {val:?}"),
        Err(err) => err,
    };
    assert_five_key_refusal_wire("n-send", net_send_err, "bad_args", "malformed_args")?;

    let net_close_err = match validate_net_close(&json!({})) {
        Ok(val) => bail!("expected malformed_args, got {val:?}"),
        Err(err) => err,
    };
    assert_five_key_refusal_wire("n-close", net_close_err, "bad_args", "malformed_args")?;

    Ok(())
}

#[test]
fn cap_ledger_default_ceiling_blocks_excluded_providers_before_actor_wildcard_and_grant_on_use()
-> Result<()> {
    let default_ceiling = default_ceiling_names();
    for excluded in [
        "http.request",
        "ws.connect",
        "net.connect",
        "loc.position",
        "client.file.read",
    ] {
        ensure!(
            !default_ceiling.contains(excluded),
            "{excluded} must be excluded from default_ceiling_names()"
        );
    }

    // Even with wildcard grant `"*"` AND `grant_on_use = true`, `CapLedger::new`
    // starts at `default_ceiling_names()`, so Excluded caps hit Step 2
    // (`outside_ceiling`) before Step 3 (`actor_denied`), Step 4 (`Allow`),
    // Step 5 (`consent_required`), or Step 6 (`AllowAndGrant`).
    let mut ledger = CapLedger::new(BTreeSet::from([String::from("*")]), true);
    ensure!(ledger.allowed() == &default_ceiling);

    ensure!(
        ledger.decide("http.request") == Decision::Deny(CapError::outside_ceiling()),
        "wildcard + grant_on_use must not bypass default ceiling for http.request"
    );
    ensure!(
        ledger.decide_for("loc.position", false) == Decision::Deny(CapError::outside_ceiling()),
        "Step 2 (outside_ceiling) must precede Step 3 (actor_denied) and Step 5 (consent_required)"
    );
    ensure!(
        !ledger.granted().contains("http.request") && !ledger.granted().contains("loc.position"),
        "Step 2 refusal must not mint durable grants"
    );

    // Step 1 (`unknown_cap`) precedes Step 2 and Step 3 even when actor_permits is false.
    ensure!(
        ledger.decide_for("no.such.cap", false) == Decision::Deny(CapError::unknown()),
        "Step 1 (unknown_cap) must precede Step 2 and Step 3"
    );
    let unknown_usage = ledger
        .usage()
        .get(UNKNOWN_CAP_USAGE_KEY)
        .ok_or_else(|| anyhow::anyhow!("missing UNKNOWN_CAP_USAGE_KEY usage entry"))?;
    ensure!(unknown_usage.allowed == 0 && unknown_usage.denied == 1);

    // Once `loc.position` is admitted into the ceiling, Step 3 (`actor_denied`)
    // precedes Step 5 (`consent_required`), and `decide("loc.position")` (with
    // actor_permits = true) hits Step 5 (`consent_required`) without minting a
    // durable grant even when `"*"` and `grant_on_use = true` are set.
    let mut widened = default_ceiling;
    widened.insert(String::from("loc.position"));
    ledger.set_allowed(widened);

    ensure!(
        ledger.decide_for("loc.position", false) == Decision::Deny(CapError::actor_denied()),
        "Step 3 (actor_denied) must precede Step 5 (consent_required)"
    );
    ensure!(
        ledger.decide("loc.position") == Decision::Deny(CapError::consent_required()),
        "Step 5 (consent_required) must block ungranted sensor cap under * + grant_on_use"
    );
    ensure!(!ledger.granted().contains("loc.position"));

    let loc_usage = ledger
        .usage()
        .get("loc.position")
        .ok_or_else(|| anyhow::anyhow!("missing loc.position usage entry"))?;
    ensure!(loc_usage.allowed == 0 && loc_usage.denied == 3);

    Ok(())
}
