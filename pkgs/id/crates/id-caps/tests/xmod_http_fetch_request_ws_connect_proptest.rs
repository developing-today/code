//! Cross-module property-based tests for `http_fetch_url`, `http_request`, and `ws_connect`.
//!
//! Covers:
//! - `http_fetch_url` host normalization, HTTPS URL validation, and entry-admission matching.
//! - `http_request` `HttpMethod::parse` round-trips, `allows_body` / `idempotent` classification,
//!   `validate_http_request`, and `filter_response_headers` allow-list enforcement.
//! - `ws_connect` `validate_ws_url`, `ws_entry_admits`, `check_negotiated_protocol`, and
//!   `validate_ws_close` invariants.

use id_caps::http_fetch_url::{
    http_fetch_entry_admits, normalize_http_fetch_host, validate_http_fetch_entry,
    validate_http_fetch_url,
};
use id_caps::http_request::{
    HttpMethod, SAFE_RESPONSE_HEADERS, filter_response_headers, validate_http_request,
};
use id_caps::ws_connect::{
    check_negotiated_protocol, validate_ws_close, validate_ws_url, ws_entry_admits,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn http_fetch_url_normalization_and_entry_admission_invariants(
        label in "[a-z][a-z0-9]{1,12}",
        tld in "(com|org|net|dev)",
        path_seg in "[a-z0-9_-]{1,16}",
    ) {
        let host = format!("{label}.{tld}");
        let upper_host = host.to_ascii_uppercase();
        prop_assert_eq!(normalize_http_fetch_host(&upper_host), host.as_str());

        // Current contract (#18746): an entry is a host with an
        // optional port, never a URL.
        let entry = host.clone();
        let norm_entry = validate_http_fetch_entry(&entry)
            .map_err(|err| TestCaseError::fail(format!("valid entry rejected: {err}")))?;
        let url = format!("https://{host}/{path_seg}");
        prop_assert!(validate_http_fetch_url(&url).is_ok());
        prop_assert!(http_fetch_entry_admits(&norm_entry, &url));

        // Current contract (#1062): http URLs validate; admission is
        // governed by the entry's port rules.
        let insecure = format!("http://{host}/{path_seg}");
        prop_assert!(validate_http_fetch_url(&insecure).is_ok());
    }

    #[test]
    fn http_request_method_parsing_validation_and_safe_header_filtering(
        method_idx in 0_usize..5,
        label in "[a-z][a-z0-9]{1,12}",
        unsafe_hdr in "x-secret-[a-z]{2,10}",
        hdr_val in "[a-z0-9_-]{1,20}",
    ) {
        let method = match method_idx {
            0 => HttpMethod::Get,
            1 => HttpMethod::Post,
            2 => HttpMethod::Put,
            3 => HttpMethod::Patch,
            _ => HttpMethod::Delete,
        };
        prop_assert_eq!(HttpMethod::parse(method.as_str()), Ok(method));
        prop_assert_eq!(method.allows_body(), !matches!(method, HttpMethod::Get));

        let args = serde_json::json!({
            "method": method.as_str(),
            "url": format!("https://{label}.example.com/api"),
        });
        let req = validate_http_request(&args)
            .map_err(|err| TestCaseError::fail(format!("valid http request rejected: {err:?}")))?;
        prop_assert_eq!(req.method, method);

        let safe_name = SAFE_RESPONSE_HEADERS[0];
        let filtered = filter_response_headers([
            (safe_name, hdr_val.as_bytes()),
            (unsafe_hdr.as_str(), hdr_val.as_bytes()),
        ]);
        prop_assert!(filtered.contains_key(safe_name));
        prop_assert!(!filtered.contains_key(&unsafe_hdr));
    }

    #[test]
    fn ws_connect_url_admission_protocol_and_close_invariants(
        label in "[a-z][a-z0-9]{1,12}",
        proto in "[a-z][a-z0-9.-]{1,14}",
        other_proto in "other-[a-z0-9]{1,10}",
        socket_id in 1_u64..100_000,
    ) {
        let wss_url = format!("wss://{label}.example.com/ws");
        let ws_url = format!("ws://{label}.example.com/ws");
        prop_assert!(validate_ws_url(&wss_url).is_some());
        // Current contract: both ws and wss URLs validate.
        prop_assert!(validate_ws_url(&ws_url).is_some());

        let entry = format!("{label}.example.com");
        prop_assert!(ws_entry_admits(&entry, &wss_url));
        prop_assert!(!ws_entry_admits(&entry, "wss://evil.example.net/ws"));

        let requested = vec![proto.clone()];
        prop_assert!(check_negotiated_protocol(&requested, Some(proto.as_str())).is_ok());
        prop_assert!(check_negotiated_protocol(&requested, Some(other_proto.as_str())).is_err());

        let close_args = serde_json::json!({ "socket_id": socket_id });
        prop_assert_eq!(validate_ws_close(&close_args), Ok(socket_id));
    }
}
