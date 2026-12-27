//! Property-based tests for `world::http_fetch` and `world::http_request`
//! URL allowlist, request validation, host-scoped credential binding,
//! response-header filtering, and `WorldLimits` / `WorldHandle` contracts.
//!
//! ABI scope: host-side native Rust property test exercising `id_caps` HTTP
//! validation helpers and `WorldHandle` HTTP fetch source policy in-process.
//! Does not export or invoke Wasm32 guest `plaza_*`
//! (`../../../examples/roc-world/ABI.md`), browser Wasm32 `web_*`
//! (`../../../examples/roc-web-wasm/ABI.md`), or native `x64musl` stdio
//! (`../../../examples/roc-stdio/platform.roc`) FFI symbols directly.

use std::collections::BTreeSet;

use id_caps::http_fetch_url::{
    http_fetch_entry_admits, validate_http_fetch_entry, validate_http_fetch_url,
};
use id_caps::http_request::{
    HostHeaderBinding, bindings_for, filter_response_headers, validate_host_header_bindings,
    validate_http_request,
};
use id_worlds::world::{WorldCore, WorldHandle, WorldLimits};
use id_worlds::world_caps::HttpFetchSource;
use proptest::prelude::*;

fn host_entry_strategy() -> impl Strategy<Value = String> {
    (
        "[a-z]{2,10}",
        "[a-z]{2,6}",
        prop::option::of(1024u16..=65535u16),
    )
        .prop_map(|(label, tld, port)| match port {
            Some(p) => format!("{label}.{tld}:{p}"),
            None => format!("{label}.{tld}"),
        })
}

fn secret_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{2,16}"
}

proptest! {
    #[test]
    fn prop_http_fetch_url_and_entry_exact_host_admission(
        entry in host_entry_strategy(),
        path in "[a-z0-9/_-]{0,24}",
    ) {
        prop_assert!(validate_http_fetch_entry(&entry).is_ok());

        let allowed_url = format!("https://{entry}/{path}");
        prop_assert!(validate_http_fetch_url(&allowed_url).is_ok());
        prop_assert!(http_fetch_entry_admits(&entry, &allowed_url));

        let sibling_url = format!("https://other-{entry}/{path}");
        prop_assert!(!http_fetch_entry_admits(&entry, &sibling_url));
    }

    #[test]
    fn prop_http_request_validation_accepts_safe_methods_and_rejects_disallowed_schemes(
        entry in host_entry_strategy(),
        path in "[a-z0-9/_-]{0,20}",
        method in prop::sample::select(vec!["GET", "POST", "PUT", "PATCH", "DELETE"]),
        bad_scheme in prop::sample::select(vec!["file", "ftp", "javascript", "data"]),
    ) {
        let ok_args = serde_json::json!({
            "url": format!("https://{entry}/{path}"),
            "method": method,
            "headers": {
                "content-type": "application/json",
                "accept": "application/json"
            }
        });
        let validated = validate_http_request(&ok_args);
        prop_assert!(validated.is_ok());
        if let Ok(req) = validated {
            prop_assert_eq!(req.method.as_str(), method);
            prop_assert!(req.url.starts_with("https://"));
        }

        let bad_args = serde_json::json!({
            "url": format!("{bad_scheme}://{entry}/{path}"),
            "method": "GET"
        });
        prop_assert!(validate_http_request(&bad_args).is_err());
    }

    #[test]
    fn prop_host_header_binding_lookup_is_host_scoped(
        bound_host in host_entry_strategy(),
        other_label in "[a-z]{2,8}",
        secret in secret_name_strategy(),
        path in "[a-z0-9/_-]{0,16}",
    ) {
        let bindings = validate_host_header_bindings(&[HostHeaderBinding {
            entry: bound_host.clone(),
            header: "Authorization".to_owned(),
            secret,
        }]);
        prop_assert!(bindings.is_ok());
        if let Ok(validated) = bindings {
            let matching_url = format!("https://{bound_host}/{path}");
            let unrelated_url = format!("https://{other_label}.unmatched.invalid/{path}");
            prop_assert_eq!(bindings_for(&validated, &matching_url).len(), 1);
            prop_assert!(bindings_for(&validated, &unrelated_url).is_empty());
        }
    }

    #[test]
    fn prop_filter_response_headers_strips_sensitive_and_preserves_safe(
        etag in "[a-z0-9]{4,16}",
        cookie in "[a-z0-9=]{4,24}",
    ) {
        let etag_header = format!("\"{}\"", etag);
        let raw: Vec<(&str, &[u8])> = vec![
            ("content-type", b"application/json"),
            ("etag", etag_header.as_bytes()),
            ("set-cookie", cookie.as_bytes()),
            ("authorization", b"Bearer hidden"),
            ("proxy-authenticate", b"Basic realm=test"),
        ];
        let filtered = filter_response_headers(raw.into_iter());
        prop_assert_eq!(
            filtered.get("content-type").map(String::as_str),
            Some("application/json")
        );
        prop_assert_eq!(
            filtered.get("etag").map(String::as_str),
            Some(etag_header.as_str())
        );
        prop_assert!(!filtered.contains_key("set-cookie"));
        prop_assert!(!filtered.contains_key("authorization"));
        prop_assert!(!filtered.contains_key("proxy-authenticate"));
    }

    #[test]
    fn prop_world_limits_http_fetch_hosts_and_invalid_source_rejection(
        hosts in proptest::collection::btree_set(host_entry_strategy(), 1..=4),
        bad_entry in prop::sample::select(vec![
            "".to_owned(),
            "https://example.com".to_owned(),
            "http://localhost:8080/path".to_owned(),
        ]),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt.is_ok());
        let Ok(rt) = rt else {
            return Ok(());
        };

        let result: anyhow::Result<()> = rt.block_on(async {
            let limits = WorldLimits {
                http_fetch_hosts: hosts,
                ..WorldLimits::default()
            };
            let core = WorldCore::new("http-fetch-req-prop-world", limits)?;
            let handle = WorldHandle::spawn(core);

            let initial = handle.http_fetch_sources().await?;
            anyhow::ensure!(initial.is_none(), "expected unset initial http_fetch_sources");

            let bad_sources = vec![HttpFetchSource {
                entry: bad_entry,
                capture_lifetime_ms: None,
            }];
            anyhow::ensure!(
                handle.set_http_fetch_sources(Some(bad_sources)).await.is_err(),
                "expected invalid HttpFetchSource entry to be rejected"
            );

            handle.shutdown().await?;
            Ok(())
        });
        prop_assert!(result.is_ok());
    }
}
