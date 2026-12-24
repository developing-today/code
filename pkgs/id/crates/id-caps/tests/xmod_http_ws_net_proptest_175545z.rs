//! Cross-module property-based tests for `http_fetch_url`, `http_request`, and `ws_connect`.
//!
//! Run telemetry: `Gemini` | `2026-12-23T17:55:45Z` (`2026-12-23T11:55:45-06:00`).

use id_caps::http_fetch_url::{
    HttpFetchSource, http_fetch_entry_admits, http_fetch_source_admits, normalize_http_fetch_host,
    validate_http_fetch_entry, validate_http_fetch_url,
};
use id_caps::http_request::HttpMethod;
use id_caps::ws_connect::{check_negotiated_protocol, validate_ws_url, ws_entry_admits};
use proptest::prelude::*;

fn arb_host_label() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9]{0,7}\\.[a-z]{2,5}"
}

fn arb_http_method() -> impl Strategy<Value = HttpMethod> {
    prop_oneof![
        Just(HttpMethod::Get),
        Just(HttpMethod::Post),
        Just(HttpMethod::Put),
        Just(HttpMethod::Patch),
        Just(HttpMethod::Delete),
    ]
}

fn arb_protocol_token() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,12}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn http_fetch_and_ws_twin_admission_parity(
        host in arb_host_label(),
        trailing_dot in any::<bool>(),
        uppercase_entry in any::<bool>(),
        non_default_port in 8000u16..=9000u16,
    ) {
        let mut entry = if uppercase_entry {
            host.to_ascii_uppercase()
        } else {
            host.clone()
        };
        if trailing_dot {
            entry.push('.');
        }

        let Ok(canon) = validate_http_fetch_entry(&entry) else {
            prop_assert!(false, "valid host entry must pass validate_http_fetch_entry");
            return Ok(());
        };
        let normalized = normalize_http_fetch_host(&host);
        prop_assert_eq!(canon.as_str(), normalized.as_str());
        // Canonicalization is idempotent.
        prop_assert_eq!(validate_http_fetch_entry(&canon).ok(), Some(canon.clone()));

        let https_url = format!("https://{host}/api/v1");
        let wss_url = format!("wss://{host}/api/v1");
        let https_non_default = format!("https://{host}:{non_default_port}/api/v1");
        let wss_non_default = format!("wss://{host}:{non_default_port}/api/v1");

        prop_assert_eq!(validate_http_fetch_url(&https_url).ok(), Some(canon.clone()));
        prop_assert_eq!(validate_ws_url(&wss_url), Some(canon));

        // Bare host admits default port for both https and wss, and rejects non-default ports.
        prop_assert!(http_fetch_entry_admits(&entry, &https_url));
        prop_assert!(ws_entry_admits(&entry, &wss_url));
        prop_assert!(!http_fetch_entry_admits(&entry, &https_non_default));
        prop_assert!(!ws_entry_admits(&entry, &wss_non_default));

        // HttpFetchSource delegates identically to http_fetch_entry_admits.
        let src = HttpFetchSource {
            entry: entry.clone(),
            capture_lifetime_ms: Some(60_000),
        };
        prop_assert_eq!(
            http_fetch_source_admits(&src, &https_url),
            http_fetch_entry_admits(&entry, &https_url)
        );
        prop_assert_eq!(
            http_fetch_source_admits(&src, &https_non_default),
            http_fetch_entry_admits(&entry, &https_non_default)
        );

        // Wildcard entries and credentialed URLs fail closed.
        let wildcard = format!("*.{host}");
        prop_assert!(validate_http_fetch_entry(&wildcard).is_err());
        let cred_http = format!("https://user:pass@{host}/");
        let cred_ws = format!("wss://user:pass@{host}/");
        prop_assert!(validate_http_fetch_url(&cred_http).is_err());
        prop_assert!(validate_ws_url(&cred_ws).is_none());
        prop_assert!(!http_fetch_entry_admits(&entry, &cred_http));
        prop_assert!(!ws_entry_admits(&entry, &cred_ws));
    }

    #[test]
    fn http_method_parse_semantics_and_json_roundtrip(method in arb_http_method()) {
        let upper = method.as_str();
        let lower = upper.to_ascii_lowercase();
        prop_assert_eq!(HttpMethod::parse(upper).ok(), Some(method));
        prop_assert_eq!(HttpMethod::parse(&lower).ok(), Some(method));
        prop_assert_eq!(method.allows_body(), method != HttpMethod::Get);
        prop_assert_eq!(
            method.idempotent(),
            !matches!(method, HttpMethod::Post | HttpMethod::Patch)
        );

        let Ok(encoded) = serde_json::to_string(&method) else {
            prop_assert!(false, "HttpMethod serialization failed");
            return Ok(());
        };
        let Ok(decoded) = serde_json::from_str::<HttpMethod>(&encoded) else {
            prop_assert!(false, "HttpMethod deserialization failed");
            return Ok(());
        };
        prop_assert_eq!(decoded, method);
    }

    #[test]
    fn ws_negotiated_protocol_strict_subset_invariant(
        offered in proptest::collection::vec(arb_protocol_token(), 0..=6),
        candidate in arb_protocol_token(),
    ) {
        prop_assert_eq!(check_negotiated_protocol(&offered, None).ok(), Some(None));
        let expected_ok = offered.iter().any(|p| p == &candidate);
        let res = check_negotiated_protocol(&offered, Some(&candidate));
        prop_assert_eq!(res.is_ok(), expected_ok);
        if let Ok(chosen) = res {
            prop_assert_eq!(chosen, Some(candidate));
        }
    }
}
