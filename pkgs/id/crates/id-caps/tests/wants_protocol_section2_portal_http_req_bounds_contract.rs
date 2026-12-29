//! Contract tests locking `WANTS_PROTOCOL.md` Section 2.2 (`portal.*` and
//! `http.request` runtime bounds) against `id_caps::portal` and
//! `id_caps::http_request`.
//!
//! While `wants_protocol_section2_network_portal_limits_contract.rs` pins the
//! numeric constants and `validate_ws_connect` / `validate_http_request` body
//! and single-header-value limits, this test locks:
//! - `portal::check_portal_message` grant-before-bounds precedence and exact
//!   `MAX_PORTAL_MESSAGE_BYTES` (16 KiB) enforcement;
//! - `portal::PortalRateWindow` exact `PORTAL_RATE_LIMIT` (32) and
//!   `PORTAL_RATE_WINDOW_MS` (60_000 ms) quota and window-reset boundaries;
//! - `http_request::validate_http_request` header-count (`16`), safe-header,
//!   case-insensitive duplicate-header, and GET-body rules;
//! - `http_request::validate_host_header_bindings` (`64` bindings, `64`-byte
//!   secret names, `.`/`..` rejection, unbindable/safe-header separation, and
//!   canonical duplicate detection); and
//! - `http_request::filter_response_headers` exact `2048`-byte value ceiling
//!   including comma-joined duplicate response headers.

use id_caps::http_request::{
    HostHeaderBinding, MAX_HOST_HEADER_BINDINGS, MAX_HTTP_REQUEST_HEADERS,
    MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES, MAX_SECRET_NAME_BYTES, filter_response_headers,
    validate_host_header_bindings, validate_http_request,
};
use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS, PortalGrants,
    PortalRateWindow, PortalRefusal, check_portal_message,
};
use id_caps::world_caps::CapError;
use serde_json::{Map, Value, json};

fn expect_err_contains<T: std::fmt::Debug>(
    result: Result<T, impl std::fmt::Display>,
    expected_substring: &str,
    context: &str,
) -> Result<(), String> {
    match result {
        Ok(value) => Err(format!(
            "{context}: expected Err containing {expected_substring:?}, got Ok({value:?})"
        )),
        Err(err) => {
            let rendered = format!("{err}");
            if rendered.contains(expected_substring) {
                Ok(())
            } else {
                Err(format!(
                    "{context}: expected Err containing {expected_substring:?}, got {rendered:?}"
                ))
            }
        }
    }
}

#[test]
fn portal_message_grant_precedence_and_16kib_size_ceiling() {
    assert_eq!(MAX_PORTAL_MESSAGE_BYTES, 16 * 1024);
    assert_eq!(PORTAL_RATE_LIMIT, 32);
    assert_eq!(PORTAL_RATE_WINDOW_MS, 60_000);

    let mut sender = PortalGrants::new();
    let mut receiver = PortalGrants::new();

    // Self-send and blank world ids fail before any grant or size check.
    let self_send = check_portal_message(
        &sender,
        &receiver,
        "world-a",
        "world-a",
        MAX_PORTAL_MESSAGE_BYTES + 1,
    );
    assert_eq!(
        self_send,
        Err(PortalRefusal::SenderNotGranted {
            peer: String::from("world-a"),
        })
    );
    if let Err(ref refusal) = self_send {
        assert_eq!(refusal.code(), "portal.sender_not_granted");
    }

    // Sender ungranted precedes receiver grant and oversize checks.
    assert_eq!(
        check_portal_message(
            &sender,
            &receiver,
            "world-a",
            "world-b",
            MAX_PORTAL_MESSAGE_BYTES + 1,
        ),
        Err(PortalRefusal::SenderNotGranted {
            peer: String::from("world-b"),
        })
    );

    // Sender revoked precedes receiver grant and oversize checks.
    sender.grant("world-b");
    assert!(sender.revoke("world-b"));
    let sender_revoked = check_portal_message(
        &sender,
        &receiver,
        "world-a",
        "world-b",
        MAX_PORTAL_MESSAGE_BYTES + 1,
    );
    assert_eq!(
        sender_revoked,
        Err(PortalRefusal::SenderRevoked {
            peer: String::from("world-b"),
        })
    );
    if let Err(ref refusal) = sender_revoked {
        assert_eq!(refusal.code(), "portal.sender_revoked");
    }

    // Receiver ungranted / revoked precedes oversize checks once sender grants.
    sender.grant("world-b");
    assert_eq!(
        check_portal_message(
            &sender,
            &receiver,
            "world-a",
            "world-b",
            MAX_PORTAL_MESSAGE_BYTES + 1,
        ),
        Err(PortalRefusal::PeerNotGranted {
            peer: String::from("world-a"),
        })
    );
    receiver.grant("world-a");
    assert!(receiver.revoke("world-a"));
    let peer_revoked = check_portal_message(
        &sender,
        &receiver,
        "world-a",
        "world-b",
        MAX_PORTAL_MESSAGE_BYTES + 1,
    );
    assert_eq!(
        peer_revoked,
        Err(PortalRefusal::PeerRevoked {
            peer: String::from("world-a"),
        })
    );
    if let Err(ref refusal) = peer_revoked {
        assert_eq!(refusal.code(), "portal.peer_revoked");
    }

    // Mutually granted: exact 16 KiB passes; 16 KiB + 1 refuses with MessageTooLarge.
    receiver.grant("world-a");
    assert_eq!(
        check_portal_message(
            &sender,
            &receiver,
            "world-a",
            "world-b",
            MAX_PORTAL_MESSAGE_BYTES
        ),
        Ok(())
    );
    let too_large = check_portal_message(
        &sender,
        &receiver,
        "world-a",
        "world-b",
        MAX_PORTAL_MESSAGE_BYTES + 1,
    );
    assert_eq!(
        too_large,
        Err(PortalRefusal::MessageTooLarge {
            bytes: MAX_PORTAL_MESSAGE_BYTES + 1,
            max: MAX_PORTAL_MESSAGE_BYTES,
        })
    );
    if let Err(ref refusal) = too_large {
        assert_eq!(refusal.code(), "portal.message_too_large");
    }
}

#[test]
fn portal_rate_window_enforces_32_per_60s_and_reset_boundary() -> Result<(), String> {
    let mut window = PortalRateWindow::new();
    let start_ms: u64 = 1_000;

    for idx in 0..PORTAL_RATE_LIMIT {
        window
            .admit(start_ms + u64::from(idx))
            .map_err(|err| format!("admit #{idx} should pass: {err:?}"))?;
    }
    assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);

    // One millisecond before window expiry still refuses and preserves quota count.
    let before_reset = start_ms + PORTAL_RATE_WINDOW_MS - 1;
    let limited = window.admit(before_reset);
    assert_eq!(
        limited,
        Err(PortalRefusal::RateLimited {
            limit: PORTAL_RATE_LIMIT,
            window_ms: PORTAL_RATE_WINDOW_MS,
        })
    );
    if let Err(ref refusal) = limited {
        assert_eq!(refusal.code(), "portal.rate_limited");
    }
    assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);

    // Exact window expiry boundary resets the window and admits message #1.
    let at_reset = start_ms + PORTAL_RATE_WINDOW_MS;
    window
        .admit(at_reset)
        .map_err(|err| format!("admit at reset boundary should pass: {err:?}"))?;
    assert_eq!(window.admitted(), 1);

    Ok(())
}

#[test]
fn http_request_and_host_header_binding_bounds_and_response_filter() -> Result<(), String> {
    // Header-count ceiling (16) precedes header allowlist checks.
    let mut too_many = Map::new();
    for idx in 0..=MAX_HTTP_REQUEST_HEADERS {
        too_many.insert(
            format!("x-disallowed-{idx}"),
            Value::String(String::from("1")),
        );
    }
    assert_eq!(
        validate_http_request(&json!({
            "url": "https://example.com/api",
            "headers": Value::Object(too_many),
        })),
        Err(CapError::bad_args_with("too_many_headers"))
    );

    // Disallowed header, case-insensitive duplicate header, and GET body rules.
    assert_eq!(
        validate_http_request(&json!({
            "url": "https://example.com/api",
            "headers": { "Authorization": "Bearer secret" },
        })),
        Err(CapError::bad_args_with("header_not_allowed"))
    );
    assert_eq!(
        validate_http_request(&json!({
            "url": "https://example.com/api",
            "headers": { "Accept": "application/json", "accept": "text/plain" },
        })),
        Err(CapError::bad_args_with("duplicate_header"))
    );
    assert_eq!(
        validate_http_request(&json!({
            "url": "https://example.com/api",
            "method": "GET",
            "body": "not-empty",
        })),
        Err(CapError::bad_args_with("body_not_allowed"))
    );
    validate_http_request(&json!({
        "url": "https://example.com/api",
        "method": "GET",
        "body": "",
    }))
    .map_err(|err| format!("empty GET body should pass: {err:?}"))?;

    // HostHeaderBinding count ceiling (64 passes, 65 refuses).
    let max_secret = "s".repeat(MAX_SECRET_NAME_BYTES);
    let max_bindings: Vec<HostHeaderBinding> = (0..MAX_HOST_HEADER_BINDINGS)
        .map(|idx| HostHeaderBinding {
            entry: format!("host-{idx}.example.com"),
            header: String::from("X-Api-Key"),
            secret: max_secret.clone(),
        })
        .collect();
    let validated = validate_host_header_bindings(&max_bindings)
        .map_err(|err| format!("exact MAX_HOST_HEADER_BINDINGS should pass: {err}"))?;
    assert_eq!(validated.len(), MAX_HOST_HEADER_BINDINGS);

    let mut over_bindings = max_bindings;
    over_bindings.push(HostHeaderBinding {
        entry: String::from("extra.example.com"),
        header: String::from("x-api-key"),
        secret: String::from("valid_secret"),
    });
    expect_err_contains(
        validate_host_header_bindings(&over_bindings),
        "at most 64 http.request header bindings may be configured",
        "65 bindings",
    )?;

    // Secret name length, path traversal components, unbindable/safe headers, and canonical duplicates.
    let over_secret = "s".repeat(MAX_SECRET_NAME_BYTES + 1);
    for bad_secret in [over_secret.as_str(), ".", "..", ""] {
        expect_err_contains(
            validate_host_header_bindings(&[HostHeaderBinding {
                entry: String::from("example.com"),
                header: String::from("x-api-key"),
                secret: String::from(bad_secret),
            }]),
            "http.request binding secret name must be 1 to 64 bytes",
            "invalid secret name",
        )?;
    }
    expect_err_contains(
        validate_host_header_bindings(&[HostHeaderBinding {
            entry: String::from("example.com"),
            header: String::from("Host"),
            secret: String::from("api_key"),
        }]),
        "http.request binding may not set the host header",
        "unbindable host header",
    )?;
    expect_err_contains(
        validate_host_header_bindings(&[HostHeaderBinding {
            entry: String::from("example.com"),
            header: String::from("Accept"),
            secret: String::from("api_key"),
        }]),
        "http.request binding may not set accept, which programs set themselves",
        "program-settable safe header",
    )?;
    expect_err_contains(
        validate_host_header_bindings(&[
            HostHeaderBinding {
                entry: String::from("Example.COM."),
                header: String::from("X-Api-Key"),
                secret: String::from("key_one"),
            },
            HostHeaderBinding {
                entry: String::from("example.com"),
                header: String::from("x-api-key"),
                secret: String::from("key_two"),
            },
        ]),
        "http.request bindings set x-api-key on example.com twice",
        "canonical duplicate binding",
    )?;

    // Response header filtering: drops unsafe headers and values exceeding 2048 bytes.
    let exact_val = "v".repeat(MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES);
    let over_val = "w".repeat(MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES + 1);
    let half_plus = "x".repeat(MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES / 2);
    let filtered = filter_response_headers([
        ("Set-Cookie", b"session=secret".as_slice()),
        ("ETag", exact_val.as_bytes()),
        ("Cache-Control", over_val.as_bytes()),
        ("Vary", half_plus.as_bytes()),
        ("Vary", half_plus.as_bytes()),
    ]);
    assert!(!filtered.contains_key("set-cookie"));
    assert_eq!(
        filtered.get("etag").map(String::as_str),
        Some(exact_val.as_str())
    );
    assert!(!filtered.contains_key("cache-control"));
    // Two 1024-byte values joined with ", " reach 2050 bytes (> 2048) and must be dropped.
    assert!(!filtered.contains_key("vary"));

    Ok(())
}
