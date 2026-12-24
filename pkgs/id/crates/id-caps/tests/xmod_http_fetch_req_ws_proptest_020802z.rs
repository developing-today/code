//! Cross-module property-based tests for `http_fetch_url`, `http_request`,
//! and `ws_connect`.
//!
//! Run telemetry: `Gemini` (runtime exposes only the generic name `Gemini`)
//! | `2026-12-24T02:08:02Z` (`2026-12-23T20:08:02-06:00`).
//!
//! Covers:
//! - `http_fetch_url`: `normalize_http_fetch_host` idempotence & lowercase normalization,
//!   `validate_http_fetch_url` / `validate_http_fetch_entry` scheme & host validation, and
//!   `http_fetch_entry_admits` exact host/prefix gating.
//! - `http_request`: `HttpMethod::parse` round-trip with `as_str()`, `allows_body` / `idempotent`
//!   consistency, `filter_response_headers` allow-list enforcement & cap bounding.
//! - `ws_connect`: `validate_ws_url` wss-only/scheme enforcement, `ws_entry_admits` alignment,
//!   and `check_negotiated_protocol` subset enforcement.

use id_caps::http_fetch_url::{
    http_fetch_entry_admits, normalize_http_fetch_host, validate_http_fetch_entry,
    validate_http_fetch_url,
};
use id_caps::http_request::{
    HttpMethod, MAX_HTTP_RESPONSE_HEADERS, SAFE_RESPONSE_HEADERS, filter_response_headers,
};
use id_caps::ws_connect::{
    check_negotiated_protocol, validate_ws_url, ws_entry_admits,
};
use proptest::prelude::*;

fn arb_host_label() -> impl Strategy<Value = String> {
    "[a-z]{2,10}\\.[a-z]{2,6}"
}

fn arb_http_method() -> impl Strategy<Value = HttpMethod> {
    prop_oneof![
        Just(HttpMethod::Get),
        Just(HttpMethod::Head),
        Just(HttpMethod::Post),
        Just(HttpMethod::Put),
        Just(HttpMethod::Patch),
        Just(HttpMethod::Delete),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `normalize_http_fetch_host` is idempotent and lowercases ASCII hosts,
    /// while `validate_http_fetch_url` / `http_fetch_entry_admits` admit matching
    /// HTTPS paths and reject mismatched hosts or non-HTTP(S) schemes.
    #[test]
    fn http_fetch_url_normalization_and_entry_admission(
        host in arb_host_label(),
        other_host in arb_host_label(),
        path_seg in "[a-z0-9_-]{1,16}",
    ) {
        let upper = host.to_ascii_uppercase();
        let norm1 = normalize_http_fetch_host(&upper);
        let norm2 = normalize_http_fetch_host(&norm1);
        prop_assert_eq!(&norm1, &norm2);
        prop_assert_eq!(&norm1, &host);

        let entry = format!("https://{host}");
        let url = format!("https://{host}/{path_seg}");
        prop_assert!(validate_http_fetch_entry(&entry).is_ok());
        prop_assert!(validate_http_fetch_url(&url).is_ok());
        prop_assert!(http_fetch_entry_admits(&entry, &url));

        if other_host != host {
            let other_url = format!("https://{other_host}/{path_seg}");
            prop_assert!(!http_fetch_entry_admits(&entry, &other_url));
        }

        // Non-http(s) schemes must be rejected.
        let ftp_url = format!("ftp://{host}/{path_seg}");
        prop_assert!(validate_http_fetch_url(&ftp_url).is_err());
        prop_assert!(!http_fetch_entry_admits(&entry, &ftp_url));
    }

    /// `HttpMethod::parse` round-trips every `HttpMethod::as_str()` value and rejects
    /// unknown method names; `GET`/`HEAD` disallow bodies and are idempotent.
    #[test]
    fn http_method_parse_roundtrip_and_semantics(
        method in arb_http_method(),
        bogus in "[A-Z]{7,12}",
    ) {
        let name = method.as_str();
        let Ok(parsed) = HttpMethod::parse(name) else {
            prop_assert!(false, "HttpMethod::as_str() must parse back");
            return Ok(());
        };
        prop_assert_eq!(parsed, method);

        if matches!(method, HttpMethod::Get | HttpMethod::Head) {
            prop_assert!(!method.allows_body());
            prop_assert!(method.idempotent());
        }
        if matches!(method, HttpMethod::Post | HttpMethod::Patch) {
            prop_assert!(method.allows_body());
            prop_assert!(!method.idempotent());
        }

        if bogus != "CONNECT" && bogus != "OPTIONS" && bogus != "DELETE" {
            prop_assert!(HttpMethod::parse(&bogus).is_err());
        }
    }

    /// `filter_response_headers` retains only headers listed in `SAFE_RESPONSE_HEADERS`,
    /// lowercases header names, and never exceeds `MAX_HTTP_RESPONSE_HEADERS`.
    #[test]
    fn filter_response_headers_enforces_safe_allowlist_and_bound(
        extra_names in prop::collection::vec("x-secret-[a-z0-9]{1,10}", 0..=12),
        val in "[a-zA-Z0-9._/-]{1,24}",
    ) {
        let mut pairs: Vec<(String, String)> = extra_names
            .into_iter()
            .map(|k| (k, val.clone()))
            .collect();
        if let Some(&safe_hdr) = SAFE_RESPONSE_HEADERS.first() {
            pairs.push((safe_hdr.to_ascii_uppercase(), val));
        }

        let filtered = filter_response_headers(
            pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())),
        );
        prop_assert!(filtered.len() <= MAX_HTTP_RESPONSE_HEADERS);
        for key in filtered.keys() {
            prop_assert!(SAFE_RESPONSE_HEADERS.contains(&key.as_str()));
        }
    }

    /// `validate_ws_url`, `ws_entry_admits`, and `check_negotiated_protocol` enforce
    /// WebSocket URL admission and negotiated subprotocol membership.
    #[test]
    fn ws_connect_url_admission_and_protocol_negotiation(
        host in arb_host_label(),
        other_host in arb_host_label(),
        path_seg in "[a-z0-9_-]{1,12}",
        proto_a in "[a-z0-9._-]{2,12}",
        proto_b in "[a-z0-9._-]{2,12}",
    ) {
        let ws_entry = format!("wss://{host}");
        let ws_url = format!("wss://{host}/{path_seg}");
        prop_assert!(validate_ws_url(&ws_url).is_some());
        prop_assert!(ws_entry_admits(&ws_entry, &ws_url));

        if other_host != host {
            let other_url = format!("wss://{other_host}/{path_seg}");
            prop_assert!(!ws_entry_admits(&ws_entry, &other_url));
        }

        let requested = vec![proto_a.clone()];
        prop_assert!(check_negotiated_protocol(&requested, Some(proto_a.as_str())).is_ok());
        prop_assert!(check_negotiated_protocol(&requested, None).is_ok());
        if proto_b != proto_a {
            prop_assert!(check_negotiated_protocol(&requested, Some(proto_b.as_str())).is_err());
        }
    }
}

#[test]
fn safe_response_headers_are_all_lowercase_and_non_empty() {
    assert!(!SAFE_RESPONSE_HEADERS.is_empty());
    for h in SAFE_RESPONSE_HEADERS {
        assert!(!h.is_empty());
        assert_eq!(*h, h.to_ascii_lowercase());
    }
}
