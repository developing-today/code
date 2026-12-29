//! Cross-module property-based tests for `http_fetch_url` x `http_request`
//! (`id-caps` audit run `2026-12-26T11:01:52Z`).
//!
//! Verifies [`id_caps::http_fetch_url`] host normalization, entry validation,
//! and URL admission alongside [`id_caps::http_request`] method parsing,
//! safe-header allowlisting, body-disallowed method checks, and request validation.

use id_caps::http_fetch_url::{
    HttpFetchSource, http_fetch_entry_admits, http_fetch_source_admits, normalize_http_fetch_host,
    validate_http_fetch_entry, validate_http_fetch_url,
};
use id_caps::http_request::{
    HttpMethod, MAX_HTTP_REQUEST_BODY_BYTES, SAFE_REQUEST_HEADERS, validate_http_request,
};
use proptest::prelude::*;
use serde_json::json;

fn arb_method() -> impl Strategy<Value = HttpMethod> {
    prop_oneof![
        Just(HttpMethod::Get),
        Just(HttpMethod::Post),
        Just(HttpMethod::Put),
        Just(HttpMethod::Patch),
        Just(HttpMethod::Delete),
    ]
}

proptest! {
    #[test]
    fn http_fetch_host_normalization_and_https_entry_admission_are_consistent(
        label in "[a-z][a-z0-9-]{1,10}",
        tld in prop_oneof![Just("example"), Just("test"), Just("invalid"), Just("org")],
        path_seg in "[a-z0-9_-]{1,12}",
    ) {
        let host_lower = format!("{label}.{tld}");
        let host_upper = host_lower.to_ascii_uppercase();
        let normalized_upper = normalize_http_fetch_host(&host_upper);
        prop_assert_eq!(normalized_upper.as_str(), host_lower.as_str());
        let dotted = format!("{host_lower}.");
        let normalized_dotted = normalize_http_fetch_host(&dotted);
        prop_assert_eq!(normalized_dotted.as_str(), host_lower.as_str());

        let Ok(canon_entry) = validate_http_fetch_entry(&host_upper) else {
            return Err(TestCaseError::fail("valid domain entry must validate"));
        };
        let url = format!("https://{host_lower}/api/{path_seg}");
        // On the current contract validate_http_fetch_url returns the
        // normalized host (the allowlist matching spelling), not a
        // canonical URL; admission checks take the URL itself.
        let Ok(canon_host) = validate_http_fetch_url(&url) else {
            return Err(TestCaseError::fail("valid https URL must validate"));
        };
        prop_assert_eq!(canon_host.as_str(), host_lower.as_str());

        prop_assert!(http_fetch_entry_admits(&canon_entry, &url));
        let source = HttpFetchSource {
            entry: canon_entry,
            capture_lifetime_ms: Some(60_000),
        };
        prop_assert!(http_fetch_source_admits(&source, &url));

        // Non-matching host must never be admitted.
        let other_url = format!("https://other-{host_lower}/api/{path_seg}");
        prop_assert!(!http_fetch_source_admits(&source, &other_url));

        // Plain HTTP is a fetch scheme on the current contract too:
        // validation passes and yields the same normalized host.
        let http_url = format!("http://{host_lower}/api/{path_seg}");
        let Ok(http_host) = validate_http_fetch_url(&http_url) else {
            return Err(TestCaseError::fail("plain http URL must validate"));
        };
        prop_assert_eq!(http_host.as_str(), host_lower.as_str());
    }

    #[test]
    fn http_method_parse_round_trip_and_body_policy_match_validate_http_request(
        method in arb_method(),
        label in "[a-z][a-z0-9]{2,8}",
        body_text in "[a-z0-9 ]{1,32}",
        include_body in any::<bool>(),
    ) {
        prop_assert_eq!(HttpMethod::parse(method.as_str()), Ok(method));
        prop_assert_eq!(
            HttpMethod::parse(&method.as_str().to_ascii_lowercase()),
            Ok(method)
        );

        let url = format!("https://{label}.example/v1/resource");
        let args = if include_body {
            json!({
                "url": url,
                "method": method.as_str(),
                "body": body_text,
            })
        } else {
            json!({
                "url": url,
                "method": method.as_str(),
            })
        };

        let res = validate_http_request(&args);
        if include_body && !method.allows_body() {
            prop_assert!(res.is_err());
        } else {
            let Ok(req) = res else {
                return Err(TestCaseError::fail("valid http request must pass validation"));
            };
            prop_assert_eq!(req.method, method);
            let expected_host = format!("{label}.example");
            prop_assert_eq!(req.host.as_str(), expected_host.as_str());
            if include_body {
                prop_assert_eq!(req.body, body_text.as_bytes());
            } else {
                prop_assert!(req.body.is_empty());
            }
        }
    }

    #[test]
    fn validate_http_request_accepts_safe_headers_and_rejects_sensitive_headers(
        safe_idx in 0usize..SAFE_REQUEST_HEADERS.len(),
        forbidden in prop_oneof![
            Just("authorization"),
            Just("cookie"),
            Just("host"),
            Just("x-forwarded-for"),
            Just("proxy-authorization"),
        ],
        val in "[a-z0-9/_.-]{1,24}",
    ) {
        let safe_name = SAFE_REQUEST_HEADERS[safe_idx];
        let ok_args = json!({
            "url": "https://api.example/items",
            "method": "GET",
            "headers": { safe_name: val },
        });
        let Ok(req) = validate_http_request(&ok_args) else {
            return Err(TestCaseError::fail("safe request header must be accepted"));
        };
        prop_assert_eq!(req.headers.len(), 1);
        prop_assert_eq!(req.headers[0].0.as_str(), safe_name);

        let bad_args = json!({
            "url": "https://api.example/items",
            "method": "GET",
            "headers": { forbidden: "secret" },
        });
        prop_assert!(validate_http_request(&bad_args).is_err());
    }

    #[test]
    fn validate_http_request_enforces_body_limit_and_rejects_bad_schemes(
        extra in 1usize..=64usize,
        bad_scheme in prop_oneof![Just("ftp"), Just("file"), Just("ws")],
    ) {
        let bad_scheme_args = json!({
            "url": format!("{bad_scheme}://api.example/data"),
            "method": "GET",
        });
        prop_assert!(validate_http_request(&bad_scheme_args).is_err());

        let oversized = "a".repeat(MAX_HTTP_REQUEST_BODY_BYTES + extra);
        let big_args = json!({
            "url": "https://api.example/upload",
            "method": "POST",
            "body": oversized,
        });
        prop_assert!(validate_http_request(&big_args).is_err());
    }
}
